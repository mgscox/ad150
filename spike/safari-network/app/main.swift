// Opened as an app, it shows the setup window. For tests:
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

final class Opened: NSObject, NSApplicationDelegate {
  func applicationShouldTerminateAfterLastWindowClosed(_: NSApplication) -> Bool { true }
}
let opened = Opened()
app.delegate = opened
app.setActivationPolicy(.regular)
let window = NSWindow(contentViewController: NSHostingController(rootView: SetupView()))
window.title = "ad150"
window.styleMask = [.titled, .closable, .miniaturizable]
window.center()
window.makeKeyAndOrderFront(nil)
app.activate()
app.run()
