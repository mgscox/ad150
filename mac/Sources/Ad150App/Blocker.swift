import Ad150Kit
import AppKit
import Observation
import ServiceManagement
import UniformTypeIdentifiers

/// Turns the blocker on and off, and knows how it is doing. The engine does the work.
@Observable final class Blocker {
    enum State: Equatable {
        /// Never turned on, or the user has taken an approval back.
        case new
        /// Waiting for the user to answer macOS. With the page of System Settings where they can,
        /// if that is the place.
        case asking(String, page: URL? = nil)
        /// Waiting for a click on the button of this name, which has macOS ask.
        case confirming(String, button: String)
        case starting, blocking, paused, removing
        case failed(String)
    }

    private(set) var state = State.paused
    private(set) var lists: [FilterList] = []
    private(set) var history: History
    /// Cookie banners the Safari extension has refused or hidden.
    private(set) var banners: History
    private(set) var isUpdatingLists = false
    private(set) var failedLists: Set<String> = []
    private(set) var choices = ListChoices()
    /// What went wrong with adding a list.
    private(set) var listProblem: String?
    private(set) var pageScripts = PageScripts()
    /// What went wrong with adding a site that goes without them.
    private(set) var siteProblem: String?
    /// How many rules Safari has no room for.
    private(set) var leftOut = 0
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
    /// Everything has been taken back, and the app can be deleted.
    private(set) var isRemoved = false
    /// Just turned on for the first time, and not yet acknowledged.
    var isFresh = false

    @ObservationIgnored let edition: Edition
    /// None in pictures of the app.
    @ObservationIgnored private let engine: (any Engine)?
    /// While the user is answering macOS, what it reports is half done.
    @ObservationIgnored private var isBusy = false
    @ObservationIgnored private var confirmed: CheckedContinuation<Void, Never>?
    @ObservationIgnored private var identifiers: [String: [String]] = [:]
    @ObservationIgnored private var tellingEngine: Task<Void, Never>?
    @ObservationIgnored private var listeningSince = ContinuousClock.now
    @ObservationIgnored private var extensionsOn: [String: Bool] = [:] {
        didSet {
            if engine != nil, extensionsOn != oldValue {
                UserDefaults.standard.set(extensionsOn, forKey: "extensionsOn")
            }
        }
    }

    /// Not all agreed to yet, and up to the user.
    var isNew: Bool { if case .confirming = state { true } else { state == .new } }

    var isOn: Bool {
        switch state {
        case .asking, .starting, .blocking: true
        case .new, .confirming, .paused, .removing, .failed: false
        }
    }

    var covered: [String] { browsers.filter { !switchedOff.contains($0) } }

    init(_ engine: any Engine) {
        (self.engine, edition) = (engine, engine.edition)
        history = Self.saved("history")
        banners = Self.saved("banners")
        extensionsOn = UserDefaults.standard.dictionary(forKey: "extensionsOn") as? [String: Bool] ?? [:]
        engine.hasStarted = { [weak self] in self?.count(from: $0, $1) }
    }

    /// For pictures of the app: made-up contents, and nothing runs.
    init(
        _ edition: Edition, showing state: State, lists: [FilterList], history: History,
        banners: History = History(), isFresh: Bool = false, choices: ListChoices = ListChoices()
    ) {
        self.choices = choices
        (engine, self.edition) = (nil, edition)
        (self.state, self.lists, self.history, self.banners) = (state, lists, history, banners)
        self.isFresh = isFresh
        pageScripts.off = ["example.com"]
        browsers = ["Safari", "Google Chrome"]
        switchedOff = ["Google Chrome"]
        unsupported = ["Firefox"]
        tidiers = [
            Tidier(browser: "Safari", state: isFresh ? .off : .on),
            Tidier(browser: "Google Chrome", state: .off),
            Tidier(browser: "Firefox", state: .unsupported),
        ]
        guard !edition.choosesBrowsers else { return }
        (browsers, switchedOff, unsupported) = (["Safari"], [], [])
        tidiers.removeAll { $0.browser != "Safari" }
    }

    /// Starts blocking, if the user has agreed to it before, and keeps an eye on it.
    func open() {
        state = .starting
        isBusy = true
        findBrowsers()
        switchedOff = SwitchedOff.read()
        choices = ListChoices.read()
        pageScripts = PageScripts.read()
        _ = copyFiles()
        opensAtLogin = SMAppService.mainApp.status == .enabled
        Task {
            if await engine?.open() == true { await turnOn() }
            isBusy = false
            while true {
                await look()
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }

    func start() {
        if let confirmed {
            self.confirmed = nil
            return confirmed.resume()
        }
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
            try await engine?.turnOff()
            state = .paused
        } catch { state = .failed(engine?.explain(error) ?? "") }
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
        (browsers, unsupported) = (names, edition.choosesBrowsers ? Set(others).sorted() : [])
        identifiers = Dictionary(uniqueKeysWithValues: known.map { ($0.name, $0.identifiers) })
        showTidiers()
    }

    /// Checks again and again while a window shows it, as the user switches it in Safari.
    func watchExtensions() async {
        guard engine != nil else { return }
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
        guard let engine, !isUpdatingLists else { return }
        failedLists = []
        isUpdatingLists = true
        let hasNews = copyFiles()
        Task {
            if hasNews { await engine.readLists() }
            await engine.updateLists()
        }
    }

    // MARK: Choosing filter lists

    /// Those the user can switch on and off, whether or not the blocker is running.
    var shownLists: [FilterList] {
        let known = Dictionary(lists.map { ($0.name, $0) }) { first, _ in first }
        return (FilterList.included + choices.own.map(\.id)).map {
            known[$0] ?? FilterList(name: $0, updated: nil)
        }
    }

    func use(_ list: String, _ wanted: Bool) {
        listProblem = nil
        failedLists.remove(list)
        var choices = choices
        if wanted { choices.off.remove(list) } else { choices.off.insert(list) }
        choose(choices)
    }

    func addList(typed: String) {
        guard let list = OwnList(typed: typed) else {
            listProblem = "That isn’t a web address."
            return
        }
        guard !choices.own.contains(where: { $0.address == list.address }) else {
            listProblem = "You already have that list."
            return
        }
        add(list)
    }

    func addList(chosen: Result<URL, any Error>) {
        do {
            let url = try chosen.get()
            let isOpen = url.startAccessingSecurityScopedResource()
            defer { if isOpen { url.stopAccessingSecurityScopedResource() } }
            let options: URL.BookmarkCreationOptions = [
                .withSecurityScope, .securityScopeAllowOnlyReadAccess,
            ]
            let list = OwnList(
                title: url.deletingPathExtension().lastPathComponent,
                file: try url.bookmarkData(options: options))
            guard try copy(url, for: list) != nil else {
                listProblem = "\(url.lastPathComponent) isn’t a filter list."
                return
            }
            add(list)
        } catch { listProblem = error.localizedDescription }
    }

    func removeList(_ list: OwnList) {
        listProblem = nil
        failedLists.remove(list.id)
        var choices = choices
        choices.own.removeAll { $0.id == list.id }
        choices.off.remove(list.id)
        choose(choices)
    }

    private func add(_ list: OwnList) {
        listProblem = nil
        var choices = choices
        choices.own.append(list)
        choose(choices)
    }

    private func choose(_ wanted: ListChoices) {
        do {
            try wanted.write()
            choices = wanted
        } catch {
            listProblem = error.localizedDescription
            return
        }
        // Reading the rules takes a while, so not once for each of several switches.
        tellingEngine?.cancel()
        tellingEngine = Task {
            do { try await Task.sleep(for: .seconds(1)) } catch { return }
            await engine?.readLists()
        }
    }

    /// Whether the copy is new. Nil if it is not a list.
    private func copy(_ url: URL, for list: OwnList) throws -> Bool? {
        let data = try Data(contentsOf: url)
        guard ListChoices.isList(data) else { return nil }
        guard let copy = ListChoices.copy(of: list) else { throw CocoaError(.fileNoSuchFile) }
        let isNew = (try? Data(contentsOf: copy)) != data
        try FileManager.default.createDirectory(
            at: copy.deletingLastPathComponent(), withIntermediateDirectories: true)
        try data.write(to: copy, options: .atomic)
        return isNew
    }

    /// Reads the lists that came from files again, in case the user has changed them. Whether any
    /// has. One that cannot be read stays as it was.
    private func copyFiles() -> Bool {
        var hasNews = false
        for list in choices.own where !choices.off.contains(list.id) {
            guard let file = list.file else { continue }
            var isStale = false
            guard
                let url = try? URL(
                    resolvingBookmarkData: file, options: [.withSecurityScope, .withoutUI],
                    bookmarkDataIsStale: &isStale)
            else {
                failedLists.insert(list.id)
                continue
            }
            let isOpen = url.startAccessingSecurityScopedResource()
            defer { if isOpen { url.stopAccessingSecurityScopedResource() } }
            if let isNew = try? copy(url, for: list) {
                hasNews = hasNews || isNew
            } else {
                failedLists.insert(list.id)
            }
        }
        return hasNews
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

    // MARK: Scripts in pages

    func putScripts(_ wanted: Bool) {
        var pageScripts = pageScripts
        pageScripts.on = wanted
        choose(pageScripts)
    }

    func putScripts(_ wanted: Bool, on site: String) {
        var pageScripts = pageScripts
        if wanted { pageScripts.off.remove(site) } else { pageScripts.off.insert(site) }
        choose(pageScripts)
    }

    func addSite(typed: String) {
        guard let site = PageScripts.site(typed: typed) else {
            siteProblem = "That isn’t a site."
            return
        }
        putScripts(false, on: site)
    }

    private func choose(_ wanted: PageScripts) {
        siteProblem = nil
        // The extension reads it when next asked for a report.
        do {
            try wanted.write()
            pageScripts = wanted
        } catch { siteProblem = error.localizedDescription }
    }

    // MARK: Removing it

    /// Takes everything back that the user agreed to.
    func removeAll() async {
        guard !isBusy else { return }
        problem = nil
        isBusy = true
        state = .removing
        defer { isBusy = false }
        do {
            try await engine?.remove()
            isRemoved = true
            if opensAtLogin { setLogin(false) }
            UserDefaults.standard.removeObject(forKey: Self.loginChoice)
            state = .new
        } catch {
            // The filter goes off first, before macOS asks for the password.
            state = .paused
            problem = engine?.explain(error)
        }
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
            problem = "Allow \(edition.name) in System Settings › General › Login Items."
        }
        opensAtLogin = status == .enabled
    }

    // MARK: Keeping it running

    private func turnOn() async {
        guard let engine else { return }
        problem = nil
        isRemoved = false
        state = .starting
        do {
            let isFirst = try await engine.turnOn(
                asking: { state = .asking($0, page: $1) },
                confirming: { why, button in
                    await withCheckedContinuation {
                        confirmed = $0
                        state = .confirming(why, button: button)
                    }
                })
            // Without the app open, nothing starts the blocker after a restart.
            if !edition.asksBeforeLogin, UserDefaults.standard.object(forKey: Self.loginChoice) == nil {
                openAtLogin(true)
            }
            if isFirst { isFresh = true }
            state = .starting
        } catch { state = .failed(engine.explain(error)) }
    }

    private func look() async {
        guard let health = await engine?.look(isBusy: { isBusy }), !isBusy else { return }
        // What went wrong stays on show until it works again.
        let hasFailed = if case .failed = state { true } else { false }
        switch health {
        case .new: if !hasFailed { state = .new }
        case .paused: if !hasFailed { state = .paused }
        case .starting: state = .starting
        case .failed(let why): state = .failed(why)
        case .running(let reports):
            for report in reports { take(report) }
            state = .blocking
            return
        }
        isUpdatingLists = false
    }

    private static func saved(_ name: String) -> History {
        let data = UserDefaults.standard.data(forKey: name)
        return data.flatMap { try? JSONDecoder().decode(History.self, from: $0) } ?? History()
    }

    private func count(from blocked: Int, _ handled: Int) {
        history.blockerStarted(at: blocked)
        banners.blockerStarted(at: handled)
        listeningSince = .now
        isUpdatingLists = false
    }

    private func record(_ total: Int, in kept: ReferenceWritableKeyPath<Blocker, History>, _ name: String) {
        let before = self[keyPath: kept]
        self[keyPath: kept].record(total: total)
        if engine != nil, self[keyPath: kept] != before {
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
        case .rulesLeftOut(let count): leftOut = count
        case .rulesLoaded: break  // For the engine.
        }
    }
}
