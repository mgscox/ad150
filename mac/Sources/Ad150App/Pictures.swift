#if DEBUG
    import Ad150Kit
    import AppKit
    import SwiftUI

    /// AD150_PICTURES=folder draws every view in every state, light and dark, and quits.
    /// The contents are made up and the blocker does not run.
    enum Pictures {
        static let folder = ProcessInfo.processInfo.environment["AD150_PICTURES"]

        static func take(_ edition: Edition) -> Bool {
            guard let folder else { return false }
            title = edition.name
            Task {
                var choices = ListChoices()
                choices.off = ["urlhaus"]
                choices.own = [OwnList(title: "my rules"), OwnList(typed: "lists.example/annoyances.txt")!]
                let lists = (FilterList.included + choices.own.map(\.id)).enumerated().map {
                    FilterList(name: $1, updated: .now.addingTimeInterval(-7300 * Double($0 + 1)))
                }
                var busy = History()
                for (ago, count) in [812, 1430, 960, 2104, 1788, 640, 1284].reversed().enumerated() {
                    busy.blockerStarted()
                    busy.record(total: count, at: .now.addingTimeInterval(-86400 * Double(ago)))
                }
                var banners = History()
                banners.record(total: 14)
                let states: [(String, Blocker)] = [
                    (
                        "blocking",
                        Blocker(
                            edition, showing: .blocking, lists: lists, history: busy, banners: banners,
                            choices: choices)
                    ),
                    ("new", Blocker(edition, showing: .new, lists: [], history: History())),
                    (
                        "asking",
                        Blocker(
                            edition, showing: .asking("Enter your password in the macOS prompt."),
                            lists: [],
                            history: History())
                    ),
                    (
                        "confirming",
                        Blocker(
                            edition,
                            showing: .confirming(
                                "Trust ad150’s certificate, so it can block ads on secure pages. macOS will ask for your password.",
                                button: "Trust Certificate"),
                            lists: [], history: History())
                    ),
                    (
                        "asking-settings",
                        Blocker(
                            edition,
                            showing: .asking(
                                "Turn on ad150 under Network Extensions.", page: URL(filePath: "/")),
                            lists: [], history: History())
                    ),
                    (
                        "fresh",
                        Blocker(edition, showing: .blocking, lists: lists, history: History(), isFresh: true)
                    ),
                    ("removing", Blocker(edition, showing: .removing, lists: lists, history: busy)),
                    ("paused", Blocker(edition, showing: .paused, lists: lists, history: busy)),
                    (
                        "failed",
                        Blocker(
                            edition,
                            showing: .failed(
                                "The blocker keeps stopping. Your browsers still work, but ads aren’t blocked."
                            ),
                            lists: [], history: busy)
                    ),
                ]
                for look in [NSAppearance.Name.aqua, .darkAqua] {
                    let suffix = look == .aqua ? "light" : "dark"
                    for (name, blocker) in states {
                        await draw(
                            MainView(blocker: blocker, close: {}), "\(folder)/window-\(name)-\(suffix).png",
                            look)
                        let panel = StatusPanel(blocker: blocker, openWindow: {}, openSettings: {})
                        await draw(panel, "\(folder)/panel-\(name)-\(suffix).png", look)
                    }
                    let tabs =
                        ["settings", "settings-lists"] + (edition.runsPageScripts ? ["settings-pages"] : [])
                    for (tab, name) in tabs.enumerated() {
                        let settings = SettingsTabs(states[0].1)
                        settings.selectedTabViewItemIndex = tab
                        await draw(settings, "\(folder)/\(name)-\(suffix).png", look)
                    }
                }
                NSApp.terminate(nil)
            }
            return true
        }

        /// In use and on a sharp display, whatever this Mac has.
        private final class Sharp: NSWindow {
            override var backingScaleFactor: CGFloat { 2 }
            override var isKeyWindow: Bool { true }
            override var isMainWindow: Bool { true }
        }
        private static var title = ""

        private static func draw(_ view: some View, _ path: String, _ look: NSAppearance.Name) async {
            await draw(NSHostingController(rootView: view), path, look)
        }

        private static func draw(_ content: NSViewController, _ path: String, _ look: NSAppearance.Name) async
        {
            let window = Sharp(contentViewController: content)
            window.title = title
            window.toolbarStyle = .preference
            window.isReleasedWhenClosed = false
            window.appearance = NSAppearance(named: look)
            window.orderFrontRegardless()
            window.makeKey()
            try? await Task.sleep(for: .milliseconds(400))
            // Twice the size, whatever the display, as the App Store's pictures need.
            guard let content = window.contentView?.superview,
                let picture = NSBitmapImageRep(
                    bitmapDataPlanes: nil, pixelsWide: Int(content.bounds.width) * 2,
                    pixelsHigh: Int(content.bounds.height) * 2, bitsPerSample: 8, samplesPerPixel: 4,
                    hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0,
                    bitsPerPixel: 0)
            else { return }
            picture.size = content.bounds.size
            content.cacheDisplay(in: content.bounds, to: picture)
            try? picture.representation(using: .png, properties: [:])?.write(to: URL(filePath: path))
            window.close()
        }
    }
#endif
