import Ad150App
import Ad150Kit
import Foundation
@preconcurrency import NetworkExtension

/// The blocker runs in a network extension inside this app, which macOS starts and hands the
/// browsers' connections.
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
        choosesBrowsers: true, isRemovable: true, stopsOnQuit: true,
        promo: Promo.view)
    var hasStarted: () -> Void = {}

    private var connection: NEVPNConnection?
    private var restarts = 0
    private var nextRestart = ContinuousClock.now

    func open() async -> Bool {
        // Opening this app has macOS end the extension, then take five seconds to notice, with
        // every new secure connection on the Mac waiting. Stopped, they go direct meanwhile.
        let manager = try? await Filter.saved()
        if let connection = manager?.connection, connection.status == .connected {
            connection.stopVPNTunnel()
        }
        return manager != nil && Trust.given
    }

    func turnOn(asking: (String) -> Void) async throws -> Bool {
        let isFirst = try await Filter.saved() == nil || !Trust.given
        if isFirst { asking("Choose Allow, so that ad150 can filter your browsers.") }
        do {
            try await Filter.switchOn()
            hasStarted()
            if !Trust.given {
                asking("Approve this Mac’s certificate with your password.")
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

    func turnOff() async throws { try await Filter.switchOff() }
    func remove() async throws { try await Filter.remove() }
    func explain(_ error: any Error) -> String { Filter.explain(error) }

    func updateLists() async {
        if let connection { _ = await Filter.ask(.updateLists, connection) }
    }

    func readLists() async {
        if let connection { _ = await Filter.ask(.readLists, connection) }
    }

    func look(isBusy: () -> Bool) async -> Health? {
        guard !isBusy() else { return nil }
        let manager: NETransparentProxyManager
        do {
            guard let saved = try await Filter.saved() else { return .new }
            manager = saved
        } catch { return nil }
        guard !isBusy() else { return nil }
        connection = manager.connection
        guard Trust.given else { return .new }
        guard manager.isEnabled else { return .paused }
        restart(manager.connection)
        guard let answer = await Filter.ask(.report, manager.connection) else {
            return restarts > 4
                ? .failed("The blocker keeps stopping. Your browsers still work, but ads aren’t blocked.")
                : .starting
        }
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
