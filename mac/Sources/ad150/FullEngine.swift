import Ad150App
import Ad150Kit
import Foundation
@preconcurrency import NetworkExtension

/// The blocker runs in a network extension, which this app has macOS install. macOS starts it, as
/// root, and hands it the browsers' connections.
final class FullEngine: Engine {
    let edition = Edition(
        name: "ad150",
        promises: [
            .init("Blocks ads without a browser extension", "shield"),
            .init("Reads secure pages, only on this Mac", "lock.desktopcomputer"),
            .init("Skips known banking and health sites", "building.columns"),
            .init("Optional extension for cookie banners", "puzzlepiece.extension"),
            .init("macOS will ask for approval", "hand.raised"),
        ],
        approver: "macOS", whilePaused: "Your browsers are going straight to the internet.",
        withoutLogin: "Without this, blocking stops when the Mac restarts, until you open ad150.",
        choosesBrowsers: true, isRemovable: true, stopsOnQuit: true)
    var hasStarted: () -> Void = {}

    private let teller = Teller()
    private var restarts = 0
    private var nextRestart = ContinuousClock.now

    func open() async -> Bool {
        (try? await Filter.saved()) != nil && Trust.given
    }

    func turnOn(asking: (String, URL?) -> Void) async throws -> Bool {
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
            hasStarted()
            guard let certificate = await certificate() else { throw Filter.Failure.noCertificate }
            try await Filter.keep(certificate)
            if !Trust.given {
                asking("Approve this Mac’s certificate with your password.", nil)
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
    }

    func explain(_ error: any Error) -> String { Filter.explain(error) }

    func updateLists() async { _ = await teller.tell(.updateLists) }
    func readLists() async { await teller.tellLists() }

    func look(isBusy: () -> Bool) async -> Health? {
        guard !isBusy() else { return nil }
        let manager: NETransparentProxyManager
        do {
            guard let saved = try await Filter.saved() else { return .new }
            manager = saved
        } catch { return nil }
        guard !isBusy() else { return nil }
        guard Trust.given else { return .new }
        guard manager.isEnabled else { return .paused }
        restart(manager.connection)
        let order = Order.report(off: SwitchedOff.read(), isTrusted: true)
        guard manager.connection.status == .connected, let answer = await teller.tell(order) else {
            return restarts > 4
                ? .failed("The blocker keeps stopping. Your browsers still work, but ads aren’t blocked.")
                : .starting
        }
        if !teller.hasLists { await teller.tellLists() }
        let reports = Report.all(in: answer)
        return reports.isEmpty
            ? .failed("The blocker couldn’t start. Your browsers still work, but ads aren’t blocked.")
            : .running(reports)
    }

    /// Starts the extension again if it has stopped. Waits longer each time, up to a minute, in
    /// case it cannot stay up.
    private func restart(_ connection: NEVPNConnection) {
        let now = ContinuousClock.now
        if connection.status == .connected, now > nextRestart + .seconds(60) { restarts = 0 }
        guard connection.status == .disconnected, now >= nextRestart else { return }
        nextRestart = now + .seconds(min(1 << restarts, 60))
        restarts = min(restarts + 1, 6)
        hasStarted()
        try? connection.startVPNTunnel()
    }
}
