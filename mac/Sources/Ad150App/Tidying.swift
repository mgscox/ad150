import Ad150Kit
import AppKit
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

    /// Opens the extension's page in the Chrome Web Store, in that browser and not the default one.
    static func openStore(in name: String) {
        let identifiers = (try? Browser.all())?.first { $0.name == name }?.identifiers ?? []
        let store = "https://chromewebstore.google.com/detail/"
        let workspace = NSWorkspace.shared
        guard let page = URL(string: store + "bfeppbdanakpgkkbpnhligglmhcjjnji"),
            let browser = identifiers.compactMap(workspace.urlForApplication(withBundleIdentifier:)).first
        else { return }
        workspace.open([page], withApplicationAt: browser, configuration: NSWorkspace.OpenConfiguration())
    }
}
