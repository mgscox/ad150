// Opened as an app, it shows the setup window and stays in the menu bar. For tests:
//   trial on|off|remove|status|log|verbose
// "verbose" has every request written to the log, from the next start.
import AppKit
import NetworkExtension
import SwiftUI

@MainActor func run(_ order: String) async throws -> String {
  let folder = Shared.folder!
  switch order {
  case "log": return try String(contentsOf: folder.appending(path: "blocker.log"), encoding: .utf8)
  case "verbose": try Data().write(to: folder.appending(path: "log-requests")); return "verbose"
  case "status":
    let manager = try await Setup.manager()
    return "\(manager.isEnabled ? "enabled" : "disabled"), state \(manager.connection.status.rawValue) (3 is connected), certificate \(Trust.given ? "" : "not ")trusted"
  case "on": try await Setup.start(); return "on"
  case "off": try await Setup.stop(); return "stopped"
  case "remove": try await Setup.remove(); return "removed"
  default: return "usage: trial on|off|remove|status|log|verbose"
  }
}

let app = NSApplication.shared
if CommandLine.arguments.count > 1 {
  app.setActivationPolicy(.accessory)
  Task { @MainActor in
    do { print(try await run(CommandLine.arguments[1])) } catch { print("failed: \(error)"); exit(1) }
    exit(0)
  }
  app.run()
}

/// The menu bar icon, and the window it opens.
@MainActor final class Opened: NSObject, NSApplicationDelegate, NSWindowDelegate, NSMenuDelegate {
  private let setup = Setup()
  private let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
  private lazy var window: NSWindow = makeWindow("ad150", SetupView(setup: setup) { [weak self] in self?.window.close() })
  private lazy var settings: NSWindow = makeWindow("ad150 Settings", SettingsView(setup: setup))

  private func makeWindow(_ title: String, _ view: some View) -> NSWindow {
    let content = NSHostingController(rootView: view)
    content.sizingOptions = .preferredContentSize
    let window = NSWindow(contentViewController: content)
    window.title = title
    window.styleMask = [.titled, .closable]
    window.isReleasedWhenClosed = false
    window.delegate = self
    window.setContentSize(content.view.fittingSize)
    window.center()
    return window
  }

  func applicationDidFinishLaunching(_: Notification) {
    let menu = NSMenu()
    menu.delegate = self
    item.menu = menu
    let main = NSMenu(), first = NSMenuItem()
    first.submenu = NSMenu()
    first.submenu!.addItem(withTitle: "Settings…", action: #selector(showSettings), keyEquivalent: ",").target = self
    first.submenu!.addItem(withTitle: "Close", action: #selector(NSWindow.performClose), keyEquivalent: "w")
    first.submenu!.addItem(withTitle: "Quit ad150", action: #selector(NSApplication.terminate), keyEquivalent: "q")
    main.addItem(first)
    NSApp.mainMenu = main
    Task {
      await setup.opened()
      while true {
        await setup.refresh()
        showState()
        try? await Task.sleep(for: .seconds(1))
      }
    }
    // At login, only the menu bar icon.
    let event = NSAppleEventManager.shared().currentAppleEvent
    let atLogin = event?.eventID == kAEOpenApplication && event?.paramDescriptor(forKeyword: keyAEPropData)?.enumCodeValue == keyAELaunchedAsLogInItem
    if atLogin { NSApp.setActivationPolicy(.accessory) } else { showWindow() }
  }

  private var title: String {
    switch setup.state {
    case .on: "Blocking ads"
    case .working: "Starting…"
    case .off: "Not blocking"
    }
  }

  private func showState() {
    let image = NSImage(systemSymbolName: setup.state == .on ? "shield.lefthalf.filled" : "shield.slash", accessibilityDescription: "ad150: \(title)")
    image?.isTemplate = true
    item.button?.image = image
    item.button?.toolTip = "ad150: \(title)"
  }

  func menuNeedsUpdate(_ menu: NSMenu) {
    menu.removeAllItems()
    menu.addItem(withTitle: title, action: nil, keyEquivalent: "")
    menu.addItem(.separator())
    if setup.state == .on { menu.addItem(withTitle: "Turn Off", action: #selector(turnOff), keyEquivalent: "").target = self }
    menu.addItem(withTitle: "Open ad150", action: #selector(showWindow), keyEquivalent: "").target = self
    menu.addItem(withTitle: "Settings…", action: #selector(showSettings), keyEquivalent: ",").target = self
    menu.addItem(.separator())
    // macOS runs the extension, so it outlives this app unless it is turned off.
    menu.addItem(withTitle: setup.state == .off ? "Quit ad150" : "Turn Off and Quit", action: #selector(NSApplication.terminate), keyEquivalent: "")
  }

  @objc private func turnOff() { Task { await setup.turnOff() } }

  @objc private func showWindow() { show(window) }
  @objc private func showSettings() { show(settings) }

  private func show(_ window: NSWindow) {
    NSApp.setActivationPolicy(.regular)
    window.makeKeyAndOrderFront(nil)
    NSApp.activate()
  }

  /// Out of the Dock, and still in the menu bar.
  func windowWillClose(_ closing: Notification) {
    let others = NSApp.windows.contains { $0 !== closing.object as? NSWindow && $0.isVisible && $0.styleMask.contains(.titled) }
    if !others { NSApp.setActivationPolicy(.accessory) }
  }

  func applicationShouldHandleReopen(_: NSApplication, hasVisibleWindows: Bool) -> Bool {
    showWindow()
    return false
  }

  /// Never leaves ad150 blocking with nothing on screen to say so, unless the Mac is shutting
  /// down or the user logging out. Then it should be on again afterwards.
  func applicationShouldTerminate(_: NSApplication) -> NSApplication.TerminateReply {
    let why = NSAppleEventManager.shared().currentAppleEvent?.attributeDescriptor(forKeyword: AEKeyword(kAEQuitReason))
    if setup.state == .off || why != nil { return .terminateNow }
    Task {
      await setup.turnOff()
      NSApp.reply(toApplicationShouldTerminate: setup.problem == nil)
    }
    return .terminateLater
  }
}
let opened = MainActor.assumeIsolated { Opened() }
app.delegate = opened
app.run()
