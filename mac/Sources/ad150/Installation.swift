import Foundation
import SystemExtensions

/// Has macOS install the network extension, or take it away again.
final class Installation: NSObject, OSSystemExtensionRequestDelegate {
    private static let identifier = "\(Bundle.main.bundleIdentifier ?? "").Network"
    /// Where System Settings lists network extensions.
    static let approvalPage = URL(
        string: "x-apple.systempreferences:com.apple.ExtensionsPreferences"
            + "?extensionPointIdentifier=com.apple.system_extension.network_extension.extension-point")
    /// The requests keep no hold on them.
    private static var running: Set<Installation> = []

    private var needsApproval: () -> Void
    private var done: CheckedContinuation<Void, any Error>?

    private init(_ needsApproval: @escaping () -> Void) { self.needsApproval = needsApproval }

    /// Also brings an installed one up to date with the app. Waits for as long as the user takes
    /// to allow it in System Settings.
    static func install(needsApproval: @escaping () -> Void = {}) async throws {
        let request = OSSystemExtensionRequest.activationRequest(
            forExtensionWithIdentifier: identifier, queue: .main)
        try await Installation(needsApproval).submit(request)
    }

    static func remove() async throws {
        let request = OSSystemExtensionRequest.deactivationRequest(
            forExtensionWithIdentifier: identifier, queue: .main)
        do { try await Installation({}).submit(request) } catch let error as OSSystemExtensionError
            where error.code == .extensionNotFound
        {}
    }

    private func submit(_ request: OSSystemExtensionRequest) async throws {
        Self.running.insert(self)
        defer { Self.running.remove(self) }
        request.delegate = self
        try await withCheckedThrowingContinuation {
            done = $0
            OSSystemExtensionManager.shared.submitRequest(request)
        }
    }

    private func finish(_ result: Result<Void, any Error>) {
        done?.resume(with: result)
        done = nil
    }

    // macOS calls these on the queue above, which is the main one.

    nonisolated func request(
        _ request: OSSystemExtensionRequest,
        actionForReplacingExtension existing: OSSystemExtensionProperties,
        withExtension new: OSSystemExtensionProperties
    ) -> OSSystemExtensionRequest.ReplacementAction { .replace }

    nonisolated func requestNeedsUserApproval(_ request: OSSystemExtensionRequest) {
        MainActor.assumeIsolated { needsApproval() }
    }

    nonisolated func request(
        _ request: OSSystemExtensionRequest, didFinishWithResult result: OSSystemExtensionRequest.Result
    ) {
        MainActor.assumeIsolated {
            finish(result == .completed ? .success(()) : .failure(Filter.Failure.needsRestart))
        }
    }

    nonisolated func request(_ request: OSSystemExtensionRequest, didFailWithError error: any Error) {
        MainActor.assumeIsolated { finish(.failure(error)) }
    }
}
