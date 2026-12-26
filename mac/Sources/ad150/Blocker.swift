import Ad150Kit
import AppKit
@preconcurrency import NetworkExtension
import Observation
import ServiceManagement
import UniformTypeIdentifiers

/// Turns the blocker on and off, and knows how it is doing. It runs in a network extension
/// inside this app, which macOS starts and hands the browsers' connections.
@Observable final class Blocker {
    enum State: Equatable {
        /// Never turned on, or the user has taken an approval back.
        case new
        /// Waiting for the user to answer macOS.
        case asking(String)
        case starting, blocking, paused
        case failed(String)
    }

    private(set) var state = State.paused
    private(set) var lists: [FilterList] = []
    private(set) var history: History
    /// Cookie banners the Safari extension has refused or hidden.
    private(set) var banners: History
    private(set) var isUpdatingLists = false
    private(set) var failedLists: Set<String> = []
    /// Browsers on this Mac that ad150 can filter, by name.
    private(set) var browsers: [String] = []
    private(set) var switchedOff: Set<String> = []
    private(set) var opensAtLogin = false
    /// Browsers on this Mac that ad150 cannot work with yet, by name.
    private(set) var unsupported: [String] = []
    /// ad150's extension in each browser on this Mac.
    private(set) var tidiers: [Tidier] = []
    /// What went wrong with a setting.
    private(set) var problem: String?
    /// Just turned on for the first time, and not yet acknowledged.
    var isFresh = false

    @ObservationIgnored private var connection: NEVPNConnection?
    /// While the user is answering macOS, what it reports is half done.
    @ObservationIgnored private var isBusy = false
    @ObservationIgnored private var restarts = 0
    @ObservationIgnored private var nextRestart = ContinuousClock.now
    @ObservationIgnored private let saves: Bool
    @ObservationIgnored private var identifiers: [String: [String]] = [:]
    @ObservationIgnored private var listeningSince = ContinuousClock.now
    @ObservationIgnored private var extensionsOn: [String: Bool] = [:] {
        didSet {
            if saves, extensionsOn != oldValue {
                UserDefaults.standard.set(extensionsOn, forKey: "extensionsOn")
            }
        }
    }

    var isOn: Bool {
        switch state {
        case .asking, .starting, .blocking: true
        case .new, .paused, .failed: false
        }
    }

    var covered: [String] { browsers.filter { !switchedOff.contains($0) } }

    init() {
        saves = true
        history = Self.saved("history")
        banners = Self.saved("banners")
        extensionsOn = UserDefaults.standard.dictionary(forKey: "extensionsOn") as? [String: Bool] ?? [:]
    }

    /// For pictures of the app: made-up contents, and nothing runs.
    init(
        showing state: State, lists: [FilterList], history: History, banners: History = History(),
        isFresh: Bool = false
    ) {
        saves = false
        (self.state, self.lists, self.history, self.banners) = (state, lists, history, banners)
        self.isFresh = isFresh
        browsers = ["Safari", "Google Chrome"]
        switchedOff = ["Google Chrome"]
        unsupported = ["Firefox"]
        tidiers = [
            Tidier(browser: "Safari", state: isFresh ? .off : .on),
            Tidier(browser: "Google Chrome", state: .off),
            Tidier(browser: "Firefox", state: .unsupported),
        ]
    }

    /// Starts blocking, if the user has agreed to it before, and keeps an eye on it.
    func open() {
        state = .starting
        isBusy = true
        findBrowsers()
        switchedOff = SwitchedOff.read()
        opensAtLogin = SMAppService.mainApp.status == .enabled
        Task {
            // Opening this app has macOS end the extension, then take five seconds to notice, with
            // every new secure connection on the Mac waiting. Stopped, they go direct meanwhile.
            let manager = try? await Filter.saved()
            if let connection = manager?.connection, connection.status == .connected {
                connection.stopVPNTunnel()
            }
            if manager != nil, Trust.given { await turnOn() } else { state = .new }
            isBusy = false
            while true {
                await look()
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }

    func start() {
        guard !isBusy else { return }
        isBusy = true
        Task {
            await turnOn()
            isBusy = false
        }
    }

    /// Browsers then go straight to the internet.
    func pause() {
        guard !isBusy else { return }
        Task { await stop() }
    }

    func stop() async {
        isBusy = true
        defer { isBusy = false }
        do {
            try await Filter.switchOff()
            state = .paused
        } catch { state = .failed(Filter.explain(error)) }
        isUpdatingLists = false
    }

    func toggle() { isOn ? pause() : start() }

    // MARK: Browsers, and ad150's extensions in them

    private func findBrowsers() {
        guard let web = URL(string: "https://example.com") else { return }
        let known = (try? Browser.all()) ?? []
        // Other apps open links too, but only a browser also opens web pages from files.
        let pages = Set(NSWorkspace.shared.urlsForApplications(toOpen: .html))
        let installed = NSWorkspace.shared.urlsForApplications(toOpen: web).filter(pages.contains)
        let names = known.filter { browser in
            browser.identifiers.contains {
                NSWorkspace.shared.urlForApplication(withBundleIdentifier: $0) != nil
            }
        }.map(\.name)
        let supported = Set(known.flatMap(\.identifiers))
        let others = installed.filter { !supported.contains(Bundle(url: $0)?.bundleIdentifier ?? "") }
            .map { $0.deletingPathExtension().lastPathComponent }
        (browsers, unsupported) = (names, Set(others).sorted())
        identifiers = Dictionary(uniqueKeysWithValues: known.map { ($0.name, $0.identifiers) })
        showTidiers()
    }

    /// Checks again and again while a window shows it, as the user switches it in Safari.
    func watchExtensions() async {
        guard saves else { return }
        findBrowsers()
        while !Task.isCancelled {
            extensionsOn["Safari"] = await Tidying.isOn() ?? false
            showTidiers()
            try? await Task.sleep(for: .seconds(2))
        }
    }

    /// Safari is asked directly. The others tell the blocker.
    private func see(_ sightings: [Sighting]) {
        for name in browsers where name != "Safari" {
            let isOpen = (identifiers[name] ?? []).contains {
                !NSRunningApplication.runningApplications(withBundleIdentifier: $0).isEmpty
            }
            extensionsOn[name] = Sighting.isOn(
                sightings.first { $0.browser == name }, before: extensionsOn[name] ?? false, isOpen: isOpen,
                listeningFor: Int((.now - listeningSince).components.seconds))
        }
        showTidiers()
    }

    private func showTidiers() {
        let found =
            browsers.map { Tidier(browser: $0, state: extensionsOn[$0] == true ? .on : .off) }
            + unsupported.map { Tidier(browser: $0, state: .unsupported) }
        if tidiers != found { tidiers = found }
    }

    func updateLists() {
        guard let connection, !isUpdatingLists else { return }
        failedLists = []
        isUpdatingLists = true
        Task { _ = await Filter.ask(.updateLists, connection) }
    }

    func cover(_ browser: String, _ wanted: Bool) {
        problem = nil
        let names = wanted ? switchedOff.subtracting([browser]) : switchedOff.union([browser])
        // The extension reads it when next asked for a report.
        do {
            try SwitchedOff.write(names)
            switchedOff = names
        } catch { problem = error.localizedDescription }
    }

    /// Takes everything back that the user agreed to.
    func removeAll() async {
        guard !isBusy else { return }
        problem = nil
        isBusy = true
        defer { isBusy = false }
        do {
            try await Filter.remove()
            if opensAtLogin { setLogin(false) }
            UserDefaults.standard.removeObject(forKey: Self.loginChoice)
            state = .new
        } catch { problem = Filter.explain(error) }
    }

    // MARK: Opening at login

    private static let loginChoice = "opensAtLogin"

    /// The user's own choice, which turning ad150 on then leaves alone.
    func openAtLogin(_ wanted: Bool) {
        UserDefaults.standard.set(wanted, forKey: Self.loginChoice)
        setLogin(wanted)
    }

    private func setLogin(_ wanted: Bool) {
        problem = nil
        do {
            if wanted { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
        } catch { problem = error.localizedDescription }
        let status = SMAppService.mainApp.status
        if status == .requiresApproval {
            problem = "Allow ad150 in System Settings › General › Login Items."
        }
        opensAtLogin = status == .enabled
    }

    // MARK: Keeping it running

    private func turnOn() async {
        problem = nil
        do {
            let isFirst = try await Filter.saved() == nil || !Trust.given
            state = isFirst ? .asking("Choose Allow, so that ad150 can filter your browsers.") : .starting
            try await Filter.switchOn()
            countFromZero()
            if !Trust.given {
                state = .asking("Approve this Mac’s certificate with your password.")
                try await Filter.trust()
            }
            // Without the app open, nothing starts the extension after a restart.
            if UserDefaults.standard.object(forKey: Self.loginChoice) == nil { openAtLogin(true) }
            restarts = 0
            if isFirst { isFresh = true }
            state = .starting
        } catch {
            // Otherwise it would go on by itself, half agreed to.
            try? await Filter.switchOff()
            state = .failed(Filter.explain(error))
        }
    }

    private func look() async {
        guard !isBusy, let manager = try? await Filter.saved(), !isBusy else {
            return
        }
        connection = manager.connection
        guard manager.isEnabled, Trust.given else {
            if case .failed = state { return }
            state = Trust.given ? .paused : .new
            return
        }
        restart(manager.connection)
        let answer = await Filter.ask(.report, manager.connection)
        guard !isBusy else { return }
        guard let answer else {
            isUpdatingLists = false
            state =
                restarts > 4
                ? .failed("The blocker keeps stopping. Your browsers still work, but ads aren’t blocked.")
                : .starting
            return
        }
        let reports = String(decoding: answer, as: UTF8.self).split(separator: "\n")
            .compactMap { Report(line: String($0)) }
        guard !reports.isEmpty else {
            state = .failed("The blocker couldn’t start. Your browsers still work, but ads aren’t blocked.")
            return
        }
        for report in reports { take(report) }
        state = .blocking
    }

    /// Starts the extension again if it has stopped. Waits longer each time, up to a minute, in
    /// case it cannot stay up.
    private func restart(_ connection: NEVPNConnection) {
        let now = ContinuousClock.now
        if connection.status == .connected, now > nextRestart + .seconds(60) { restarts = 0 }
        guard connection.status == .disconnected, now >= nextRestart else { return }
        nextRestart = now + .seconds(min(1 << restarts, 60))
        restarts = min(restarts + 1, 6)
        countFromZero()
        try? connection.startVPNTunnel()
    }

    private static func saved(_ name: String) -> History {
        let data = UserDefaults.standard.data(forKey: name)
        return data.flatMap { try? JSONDecoder().decode(History.self, from: $0) } ?? History()
    }

    private func countFromZero() {
        history.blockerStarted()
        banners.blockerStarted()
        listeningSince = .now
    }

    private func record(_ total: Int, in kept: ReferenceWritableKeyPath<Blocker, History>, _ name: String) {
        let before = self[keyPath: kept]
        self[keyPath: kept].record(total: total)
        if saves, self[keyPath: kept] != before {
            UserDefaults.standard.set(try? JSONEncoder().encode(self[keyPath: kept]), forKey: name)
        }
    }

    private func take(_ report: Report) {
        switch report {
        case .status(let blocked, let handled, let sightings, let lists):
            // A list that arrives makes up for failing before.
            for list in lists where list.updated != self.lists.first(where: { $0.id == list.id })?.updated {
                failedLists.remove(list.name)
            }
            if self.lists != lists { self.lists = lists }
            see(sightings)
            record(blocked, in: \.history, "history")
            record(handled, in: \.banners, "banners")
        case .listFailed(let name): failedLists.insert(name)
        case .listsChecked: isUpdatingLists = false
        }
    }
}
