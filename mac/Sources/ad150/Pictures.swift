#if DEBUG
    import Ad150Kit
    import AppKit
    import SwiftUI

    /// AD150_PICTURES=folder draws every view in every state, light and dark, and quits.
    /// The contents are made up and the blocker does not run.
    enum Pictures {
        static func take() -> Bool {
            guard let folder = ProcessInfo.processInfo.environment["AD150_PICTURES"] else { return false }
            Task {
                let names = [
                    "easylist", "easyprivacy", "urlhaus", "ublock-filters", "ublock-privacy",
                    "ublock-unbreak",
                    "ublock-quick-fixes", "ublock-badware", "peter-lowe",
                ]
                let lists = names.enumerated().map {
                    FilterList(name: $1, updated: .now.addingTimeInterval(-7300 * Double($0 + 1)))
                }
                var busy = History()
                for (ago, count) in [812, 1430, 960, 2104, 1788, 640, 1284].reversed().enumerated() {
                    busy.blockerStarted()
                    busy.record(total: count, at: .now.addingTimeInterval(-86400 * Double(ago)))
                }
                let states: [(String, Blocker)] = [
                    ("blocking", Blocker(showing: .blocking, lists: lists, history: busy)),
                    ("waiting", Blocker(showing: .waiting, lists: lists, history: History())),
                    ("paused", Blocker(showing: .paused, lists: lists, history: busy)),
                    (
                        "failed",
                        Blocker(
                            showing: .failed(
                                "Another copy of ad150 is already running. Quit it, then try again."),
                            lists: [], history: busy)
                    ),
                ]
                for look in [NSAppearance.Name.aqua, .darkAqua] {
                    let suffix = look == .aqua ? "light" : "dark"
                    for (name, blocker) in states {
                        await draw(MainView(blocker: blocker), "\(folder)/window-\(name)-\(suffix).png", look)
                        let panel = StatusPanel(blocker: blocker, openWindow: {}, openSettings: {})
                        await draw(panel, "\(folder)/panel-\(name)-\(suffix).png", look)
                    }
                    await draw(SettingsView(blocker: states[0].1), "\(folder)/settings-\(suffix).png", look)
                }
                NSApp.terminate(nil)
            }
            return true
        }

        private static func draw(_ view: some View, _ path: String, _ look: NSAppearance.Name) async {
            let window = NSWindow(contentViewController: NSHostingController(rootView: view))
            window.isReleasedWhenClosed = false
            window.appearance = NSAppearance(named: look)
            window.orderFrontRegardless()
            window.makeKey()
            try? await Task.sleep(for: .milliseconds(400))
            guard let content = window.contentView?.superview,
                let picture = content.bitmapImageRepForCachingDisplay(in: content.bounds)
            else { return }
            content.cacheDisplay(in: content.bounds, to: picture)
            try? picture.representation(using: .png, properties: [:])?.write(to: URL(filePath: path))
            window.close()
        }
    }
#endif
