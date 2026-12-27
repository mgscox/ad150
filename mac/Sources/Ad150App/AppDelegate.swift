import AppKit
import SwiftUI

/// Each version's program starts the app with its own engine.
public enum Ad150 {
    public static func run(_ engine: any Engine) {
        let delegate = AppDelegate(engine)
        NSApplication.shared.delegate = delegate
        // The application does not keep its delegate alive.
        withExtendedLifetime(delegate) { NSApplication.shared.run() }
    }
}

/// AppKit owns the windows, so that closing one only hides it, and so that ad150 can
/// leave the Dock and live in the status bar alone.
final class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate, NSMenuItemValidation {
    private let blocker: Blocker
    private var name: String { blocker.edition.name }
    private var statusItem: NSStatusItem?
    private let popover = NSPopover()
    private lazy var window: NSWindow = makePlainWindow(
        title: blocker.edition.name,
        MainView(blocker: blocker, close: { [weak self] in self?.window.performClose(nil) }))
    private lazy var settings: NSWindow = {
        let window = makeWindow(title: "Settings", SettingsTabs(blocker))
        window.toolbarStyle = .preference
        window.center()
        return window
    }()

    init(_ engine: any Engine) {
        blocker = Blocker(engine)
    }

    func applicationWillFinishLaunching(_ notification: Notification) {
        UserDefaults.standard.register(defaults: [GeneralSettings.showsStatusItem: true])
        NSApp.mainMenu = makeMenu()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        #if DEBUG
            if Pictures.take(blocker.edition) { return }
            if ProcessInfo.processInfo.environment["AD150_DARK"] != nil {
                NSApp.appearance = NSAppearance(named: .darkAqua)
            }
        #endif
        let event = NSAppleEventManager.shared().currentAppleEvent
        let atLogin =
            event?.eventID == kAEOpenApplication
            && event?.paramDescriptor(forKeyword: keyAEPropData)?.enumCodeValue == keyAELaunchedAsLogInItem

        popover.behavior = .transient
        popover.hasFullSizeContent = true
        let panel = NSHostingController(
            rootView: StatusPanel(
                blocker: blocker, openWindow: { [weak self] in self?.showMainWindow(nil) },
                openSettings: { [weak self] in self?.showSettings(nil) }))
        panel.sizingOptions = .preferredContentSize
        popover.contentViewController = panel

        blocker.open()
        updateStatusItem()
        NotificationCenter.default.addObserver(
            self, selector: #selector(settingsChanged), name: UserDefaults.didChangeNotification, object: nil)
        Task { [weak self, blocker] in
            for await state in Observations({ blocker.state }) {
                self?.showInStatusBar(state)
                // System Settings is likely in front, from the step before.
                if case .confirming = state {
                    self?.showMainWindow(nil)
                    NSApp.requestUserAttention(.criticalRequest)
                }
            }
        }
        // Started by the system rather than by a person: stay out of the way.
        if atLogin && statusItem != nil { updateDock() } else { showMainWindow(nil) }
        #if DEBUG
            // Presses the status bar item, for checking the panel without a hand on the mouse.
            if ProcessInfo.processInfo.environment["AD150_PRESS"] != nil {
                Task {
                    try? await Task.sleep(for: .seconds(2))
                    window.performClose(nil)
                    statusItem?.button?.performClick(nil)
                }
            }
        #endif
    }

    /// macOS runs the extension, so it outlives this app unless it is turned off. ad150 never
    /// blocks with nothing on screen to say so, unless the Mac is shutting down or the user is
    /// logging out.
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        let why = NSAppleEventManager.shared().currentAppleEvent?
            .attributeDescriptor(forKeyword: AEKeyword(kAEQuitReason))
        if !blocker.edition.stopsOnQuit || !blocker.isOn || why != nil { return .terminateNow }
        Task {
            await blocker.stop()
            sender.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { false }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        showMainWindow(nil)
        return false
    }

    // MARK: Windows

    /// One with nothing but a view, up to its top edge.
    private func makePlainWindow(title: String, _ view: some View) -> NSWindow {
        let content = NSHostingController(rootView: view)
        content.sizingOptions = .preferredContentSize
        let window = makeWindow(title: title, content)
        window.styleMask.insert(.fullSizeContentView)
        window.titlebarAppearsTransparent = true
        window.titleVisibility = .hidden
        window.isMovableByWindowBackground = true
        addSettingsButton(to: window)
        place(window)
        return window
    }

    private func makeWindow(title: String, _ content: NSViewController) -> NSWindow {
        let window = NSWindow(contentViewController: content)
        window.title = title
        window.styleMask = [.titled, .closable, .miniaturizable]
        window.isReleasedWhenClosed = false
        window.delegate = self
        return window
    }

    /// Where it was the last time.
    private func place(_ window: NSWindow) {
        // Its full size first: a place restored to a window still growing ends up wrong.
        if let content = window.contentViewController { window.setContentSize(content.view.fittingSize) }
        if !window.setFrameUsingName(window.title) { window.center() }
        window.setFrameAutosaveName(window.title)
    }

    private func addSettingsButton(to window: NSWindow) {
        let button = NSHostingView(
            rootView: Button("Settings", systemImage: "gearshape") { [weak self] in self?.showSettings(nil) }
                .labelStyle(.iconOnly).buttonStyle(.borderless).help("Settings")
                .padding(.horizontal, 12))
        button.frame.size = button.fittingSize
        let holder = NSTitlebarAccessoryViewController()
        holder.view = button
        holder.layoutAttribute = .trailing
        window.addTitlebarAccessoryViewController(holder)
    }

    private func show(_ window: NSWindow) {
        popover.performClose(nil)
        NSApp.setActivationPolicy(.regular)
        NSApp.activate()
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(nil)
    }

    @objc func showMainWindow(_ sender: Any?) { show(window) }
    @objc func showSettings(_ sender: Any?) { show(settings) }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        sender.orderOut(nil)
        updateDock()
        return false
    }

    /// In the Dock while there is a window, or when there is nowhere else to find it.
    private func updateDock() {
        let hasWindow = [window, settings].contains { $0.isVisible || $0.isMiniaturized }
        let policy: NSApplication.ActivationPolicy = hasWindow || statusItem == nil ? .regular : .accessory
        if NSApp.activationPolicy() != policy { NSApp.setActivationPolicy(policy) }
    }

    // MARK: Status bar

    @objc nonisolated private func settingsChanged() {
        Task { @MainActor in updateStatusItem() }
    }

    private func updateStatusItem() {
        let wanted = UserDefaults.standard.bool(forKey: GeneralSettings.showsStatusItem)
        guard wanted != (statusItem != nil) else { return }
        if wanted {
            let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
            item.button?.target = self
            item.button?.action = #selector(togglePanel)
            statusItem = item
            showInStatusBar(blocker.state)
        } else if let item = statusItem {
            popover.performClose(nil)
            NSStatusBar.system.removeStatusItem(item)
            statusItem = nil
        }
        updateDock()
    }

    private func showInStatusBar(_ state: Blocker.State) {
        let image = NSImage(
            systemSymbolName: state.symbol, accessibilityDescription: "\(name): \(blocker.title)")
        image?.isTemplate = true
        statusItem?.button?.image = image
        statusItem?.button?.toolTip = "\(name): \(blocker.title)"
    }

    @objc private func togglePanel() {
        guard let button = statusItem?.button else { return }
        if popover.isShown { return popover.performClose(nil) }
        NSApp.activate()
        // Otherwise it copies the status bar, which can be dark over a light system.
        popover.appearance = NSApp.effectiveAppearance
        popover.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
        popover.contentViewController?.view.window?.makeFirstResponder(nil)
    }

    // MARK: Menus

    @objc private func toggleBlocking(_ sender: Any?) { blocker.toggle() }
    @objc private func updateLists(_ sender: Any?) { blocker.updateLists() }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        switch item.action {
        case #selector(toggleBlocking):
            item.title =
                blocker.isOn ? "Pause Blocking" : blocker.isNew ? "Turn On" : "Resume Blocking"
        case #selector(updateLists): return blocker.canUpdateLists
        default: break
        }
        return true
    }

    private func makeMenu() -> NSMenu {
        func item(_ title: String, _ action: Selector?, _ key: String = "", _ target: AnyObject? = nil)
            -> NSMenuItem
        {
            let item = NSMenuItem(title: title, action: action, keyEquivalent: key)
            item.target = target
            return item
        }
        let hideOthers = item("Hide Others", #selector(NSApplication.hideOtherApplications), "h")
        hideOthers.keyEquivalentModifierMask = [.command, .option]
        let menus: [(String, [NSMenuItem])] = [
            (
                name,
                [
                    item("About \(name)", #selector(NSApplication.orderFrontStandardAboutPanel(_:))),
                    .separator(),
                    item("Settings…", #selector(showSettings), ",", self), .separator(),
                    item("Hide \(name)", #selector(NSApplication.hide), "h"), hideOthers,
                    item("Show All", #selector(NSApplication.unhideAllApplications)), .separator(),
                    item("Quit \(name)", #selector(NSApplication.terminate), "q"),
                ]
            ),
            (
                "Blocking",
                [
                    item("Pause Blocking", #selector(toggleBlocking), "p", self),
                    item("Update Filter Lists", #selector(updateLists), "r", self),
                ]
            ),
            (
                "Window",
                [
                    item("Close", #selector(NSWindow.performClose), "w"),
                    item("Minimize", #selector(NSWindow.performMiniaturize), "m"), .separator(),
                    item(name, #selector(showMainWindow), "0", self),
                ]
            ),
        ]
        let bar = NSMenu()
        for (title, items) in menus {
            let menu = NSMenu(title: title)
            menu.items = items
            let holder = NSMenuItem(title: title, action: nil, keyEquivalent: "")
            holder.submenu = menu
            bar.addItem(holder)
            if title == "Window" { NSApp.windowsMenu = menu }
        }
        return bar
    }
}
