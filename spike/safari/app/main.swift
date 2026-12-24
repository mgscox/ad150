// Safari finds an extension through the app it comes in. That is all this app is for.
import SafariServices

let identifier = "com.ad150.safari-trial"

if CommandLine.arguments.contains("--check") {
  let answer = Link.ask(["ask": "page", "url": "https://example.com/"])
  print(answer == nil ? "ad150 did not answer" : "ad150 answered")
  exit(answer == nil ? 1 : 0)
}

class Delegate: NSObject, NSApplicationDelegate {
  let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 420, height: 130), styleMask: [.titled, .closable], backing: .buffered, defer: false)

  func applicationDidFinishLaunching(_ notification: Notification) {
    let text = NSTextField(wrappingLabelWithString: "Safari now knows about the ad150 trial extension. Turn it on in Safari's Extensions settings.")
    let button = NSButton(title: "Open Safari’s Extensions Settings", target: self, action: #selector(open))
    let stack = NSStackView(views: [text, button])
    stack.orientation = .vertical
    stack.edgeInsets = NSEdgeInsets(top: 20, left: 20, bottom: 20, right: 20)
    window.title = "ad150 Safari trial"
    window.contentView = stack
    window.center()
    window.makeKeyAndOrderFront(nil)
    NSApp.activate()
  }

  @objc func open() {
    SFSafariApplication.showPreferencesForExtension(withIdentifier: identifier + ".Extension") { error in
      guard let error else { return }
      DispatchQueue.main.async { NSAlert(error: error).runModal() }
    }
  }

  func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }
}

let delegate = Delegate()
NSApplication.shared.delegate = delegate
NSApplication.shared.setActivationPolicy(.regular)
NSApplication.shared.run()
