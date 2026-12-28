import Ad150App
import Ad150Kit
import CoreGraphics
import Foundation
@preconcurrency import NetworkExtension

/// The blocker runs in a network extension, which this app has macOS install. macOS starts it, as
/// root, and hands it the browsers' connections.
final class FullEngine: Engine {
    let edition = Edition(
        name: "ad150",
        promises: [
            .init("Blocks ads without a browser extension", "xmark.rectangle"),
            .init("Reads secure pages, only on this Mac", "lock.desktopcomputer"),
            .init("Skips known banking and health sites", "building.columns"),
            .init("Optional extension for cookie banners", "puzzlepiece.extension"),
            .init("macOS will ask for approval", "hand.raised"),
        ],
        approver: "macOS", whilePaused: "Your browsers are going straight to the internet.",
        withoutLogin: "Without this, blocking stops when the Mac restarts, until you open ad150.",
        choosesBrowsers: true, isRemovable: true, stopsOnQuit: true, runsPageScripts: true,
        promo: Promo.view)
    var hasStarted: (_ blocked: Int, _ banners: Int) -> Void = { _, _ in }

    private let teller = Teller()
    private var restarts = 0
    private var nextRestart = ContinuousClock.now

    func open() async -> Bool {
        (try? await Filter.saved()) != nil && Trust.given
    }

    func turnOn(asking: (String, URL?) -> Void, confirming: (String, String) async -> Void) async throws
        -> Bool
    {
        let isFirst = try await Filter.saved() == nil || !Trust.given
        // Each time, so that a new version of the app brings its own along.
        try await withoutActuallyEscaping(asking) { asking in
            try await Installation.install {
                asking("Turn on ad150 under Network Extensions.", Installation.approvalPage)
            }
        }
        if isFirst { asking("Choose Allow, so that ad150 can filter your browsers.", nil) }
        do {
            try await Filter.switchOn()
            guard let certificate = await certificate() else { throw Filter.Failure.noCertificate }
            try await Filter.keep(certificate)
            if !Trust.given {
                await confirming(
                    "Trust ad150’s certificate, so it can block ads on secure pages. macOS will ask for your password.",
                    "Trust Certificate")
                asking("Enter your password in the macOS prompt.", nil)
                try await Filter.trust()
            }
        } catch {
            // Otherwise it would go on by itself, half agreed to.
            try? await Filter.switchOff()
            throw error
        }
        restarts = 0
        return isFirst
    }

    /// The network extension has just started, and may still be making it.
    private func certificate() async -> Data? {
        for _ in 0..<25 {
            if let found = await teller.tell(.certificate), !found.isEmpty { return found }
            try? await Task.sleep(for: .milliseconds(200))
        }
        return nil
    }

    func turnOff() async throws {
        teller.hangUp()
        try await Filter.switchOff()
    }

    func remove() async throws {
        teller.hangUp()
        try await Filter.remove()
        // It is root's folder, so only the network extension can. It refuses until it has stopped.
        let deadline = ContinuousClock.now + .seconds(5)
        while await teller.tell(.forget) == nil, .now < deadline {
            try? await Task.sleep(for: .milliseconds(200))
        }
        teller.hangUp()
        try await Installation.remove()
        Shared.deleteDownloads()
    }

    func explain(_ error: any Error) -> String { Filter.explain(error) }

    func updateLists() async { _ = await teller.tell(.updateLists) }
    func readLists() async { await teller.tellLists() }

    func look(isBusy: () -> Bool) async -> Health? {
        guard !isBusy() else { return nil }
        // Someone else is using the Mac, and the network extension serves one user at a time.
        guard isInFront else {
            teller.hangUp()
            return nil
        }
        let manager: NETransparentProxyManager
        do {
            guard let saved = try await Filter.saved() else { return .new }
            manager = saved
        } catch { return nil }
        guard !isBusy() else { return nil }
        // Hanging up has it leave this user's browsers alone, which would refuse the certificate.
        guard Trust.given, manager.isEnabled else {
            teller.hangUp()
            return Trust.given ? .paused : .new
        }
        restart(manager.connection)
        // Before the first report, which is when it begins to filter.
        if !teller.hasLists, manager.connection.status == .connected { await teller.tellLists() }
        let order = Order.report(
            off: SwitchedOff.read(), isTrusted: true, pageScripts: PageScripts.read())
        guard manager.connection.status == .connected, let answer = await teller.tell(order) else {
            return restarts > 4
                ? .failed("The blocker keeps stopping. Your browsers still work, but ads aren’t blocked.")
                : .starting
        }
        var reports = Report.all(in: answer)
        if !teller.hasReported {
            // It may have been running for a while, and for someone else.
            reports.removeAll { if case .status = $0 { false } else { true } }
            if case .status(let blocked, let banners, _, _)? = reports.first {
                hasStarted(blocked, banners)
                teller.hasReported = true
            }
        }
        return reports.isEmpty
            ? .failed("The blocker couldn’t start. Your browsers still work, but ads aren’t blocked.")
            : .running(reports)
    }

    /// Whether it is this user who is at the screen, when several are logged in.
    private var isInFront: Bool {
        let session = CGSessionCopyCurrentDictionary() as? [String: Any]
        return session?[kCGSessionOnConsoleKey as String] as? Bool ?? true
    }

    /// Starts the extension again if it has stopped. Waits longer each time, up to a minute, in
    /// case it cannot stay up.
    private func restart(_ connection: NEVPNConnection) {
        let now = ContinuousClock.now
        if connection.status == .connected, now > nextRestart + .seconds(60) { restarts = 0 }
        guard connection.status == .disconnected, now >= nextRestart else { return }
        nextRestart = now + .seconds(min(1 << restarts, 60))
        restarts = min(restarts + 1, 6)
        teller.hangUp()
        try? Filter.start(connection)
    }
}
