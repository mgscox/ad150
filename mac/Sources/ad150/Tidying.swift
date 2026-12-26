import Foundation
import SafariServices

/// The Safari extension inside this app, which refuses cookie banners and hides what is left of
/// ads. Only the user can switch it on, in Safari.
nonisolated enum Tidying {
    private static var identifier: String { "\(Bundle.main.bundleIdentifier ?? "").Safari" }

    /// Nil if Safari cannot say.
    static func isOn() async -> Bool? {
        await withCheckedContinuation { told in
            // Typed, as Apple marks it for the main thread but calls it on another, which ends the app.
            let answer: @Sendable (SFSafariExtensionState?, (any Error)?) -> Void = { state, _ in
                told.resume(returning: state?.isEnabled)
            }
            SFSafariExtensionManager.getStateOfSafariExtension(
                withIdentifier: identifier, completionHandler: answer)
        }
    }

    /// Opens Safari's settings at the extension.
    static func showSetting() {
        let done: @Sendable ((any Error)?) -> Void = { _ in }
        SFSafariApplication.showPreferencesForExtension(withIdentifier: identifier, completionHandler: done)
    }
}
