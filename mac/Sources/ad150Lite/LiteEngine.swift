import Ad150App
import Ad150Kit
import CAd150
import Foundation
import SafariServices

/// Safari does the blocking, by rules that this app writes from the filter lists and its extension
/// hands over. The app also answers the extension's questions. It sees no connections.
final class LiteEngine: Engine {
    enum Failure: Error { case noFolder, didNotStart, notSwitchedOn, refused }

    let edition = Edition(
        name: "ad150 Lite",
        promises: [
            .init("Blocks ads and trackers in Safari", "shield"),
            .init("Refuses cookie banners", "hand.raised"),
            .init("Keeps its filter lists up to date", "arrow.triangle.2.circlepath"),
            .init("Sends nothing about you anywhere", "lock.desktopcomputer"),
            .init("You switch it on in Safari’s settings", "switch.2"),
        ],
        approver: "Safari", whilePaused: "Safari isn’t being filtered.",
        withoutLogin: "Without this, some ads show after the Mac restarts, until you open ad150 Lite.",
        choosesBrowsers: false, isRemovable: false, stopsOnQuit: false, asksBeforeLogin: true,
        promo: Promo.view)
    var hasStarted: (_ blocked: Int, _ banners: Int) -> Void = { _, _ in }

    private let web = "\(Bundle.main.bundleIdentifier ?? "").Safari"
    private var isRunning = false
    /// Whether Safari would not take the rules.
    private var areRefused = false

    /// While this file is there, the extension takes its rules back within a minute.
    private var pauses: URL? { Shared.folder?.appending(path: "paused") }
    private var isPaused: Bool { pauses.map { FileManager.default.fileExists(atPath: $0.path) } ?? false }

    func open() async -> Bool {
        try? await start()
        return false  // Safari goes on by itself, so there is nothing to turn on.
    }

    private func start() async throws {
        guard !isRunning else { return }
        guard let folder = Shared.folder else { throw Failure.noFolder }
        // Reading the lists is a second or so of solid work.
        guard await Task.detached(operation: { ad150_lite_start(folder.path, Fetch.list) }).value == 0 else {
            throw Failure.didNotStart
        }
        isRunning = true
        hasStarted(0, 0)
    }

    func turnOn(asking: (String, URL?) -> Void, confirming: (String, String) async -> Void) async throws
        -> Bool
    {
        try await start()
        if let pauses { try? FileManager.default.removeItem(at: pauses) }
        areRefused = false
        guard await !isOn() else { return false }
        asking("In Safari’s settings, tick ad150 Lite.", nil)
        await showSettings()
        // For as long as it may take to find it.
        for _ in 0..<300 {
            if await isOn() { return true }
            try await Task.sleep(for: .seconds(1))
        }
        throw Failure.notSwitchedOn
    }

    func turnOff() async throws {
        if let pauses { try Data().write(to: pauses) }
    }

    func remove() async throws {}
    func updateLists() async { ad150_update_lists() }
    func readLists() async { await Task.detached { ad150_read_lists() }.value }

    func look(isBusy: () -> Bool) async -> Health? {
        guard !isBusy() else { return nil }
        let isOn = await isOn()
        guard !isBusy() else { return nil }
        guard isRunning else { return .failed(explain(Failure.didNotStart)) }
        guard isOn else { return .new }
        guard !isPaused else { return .paused }
        var room = [UInt8](repeating: 0, count: 65536)
        let length = ad150_report(&room, room.count)
        let reports = Report.all(in: Data(room.prefix(length)))
        for case .rulesLoaded(let went) in reports { areRefused = !went }
        return areRefused ? .failed(explain(Failure.refused)) : .running(reports)
    }

    func explain(_ error: any Error) -> String {
        switch error {
        case Failure.notSwitchedOn: "ad150 Lite is off in Safari’s settings, under Extensions."
        case Failure.refused: "Safari couldn’t load the rules. Ads aren’t all blocked."
        case Failure.noFolder, Failure.didNotStart: "ad150 Lite couldn’t start. Ads aren’t all blocked."
        default: error.localizedDescription
        }
    }

    // MARK: Safari

    private func isOn() async -> Bool {
        await withCheckedContinuation { told in
            // Typed, as Safari calls back on another thread than Apple's headers say.
            let answer: @Sendable (SFSafariExtensionState?, (any Error)?) -> Void = { state, _ in
                told.resume(returning: state?.isEnabled ?? false)
            }
            SFSafariExtensionManager.getStateOfSafariExtension(
                withIdentifier: web, completionHandler: answer)
        }
    }

    private func showSettings() async {
        await withCheckedContinuation { (shown: CheckedContinuation<Void, Never>) in
            let done: @Sendable ((any Error)?) -> Void = { _ in shown.resume() }
            SFSafariApplication.showPreferencesForExtension(withIdentifier: web, completionHandler: done)
        }
    }
}
