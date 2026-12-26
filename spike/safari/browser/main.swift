// Safari's engine in a throwaway app, with its own proxy and certificate trust.
// usage: webkit ROOT.der [EXTENSION.appex LINK_FOLDER]
// Commands on stdin: "proxy PORT" | "go URL" | "js CODE" | "popup CODE", which
// runs in the extension's popup. Each but the first gets one reply.
import AppKit
import Network
import WebKit

let args = CommandLine.arguments
let root = SecCertificateCreateWithData(nil, try! Data(contentsOf: URL(fileURLWithPath: args[1])) as CFData)!

func say(_ message: [String: Any]) {
  var line = try! JSONSerialization.data(withJSONObject: message)
  line.append(10)
  FileHandle.standardOutput.write(line)
}

final class Browser: NSObject, WKNavigationDelegate, WKWebExtensionControllerDelegate, WKWebExtensionTab, WKWebExtensionWindow {
  let store = WKWebsiteDataStore.nonPersistent()
  lazy var controller = {
    let configuration = WKWebExtensionController.Configuration.nonPersistent()
    configuration.defaultWebsiteDataStore = store // The extension's own requests use the proxy too.
    return WKWebExtensionController(configuration: configuration)
  }()
  var web: WKWebView!
  var window: NSWindow!
  var context: WKWebExtensionContext!
  var forPopup = ""

  func start() async throws {
    let configuration = WKWebViewConfiguration()
    configuration.websiteDataStore = store
    configuration.webExtensionController = controller
    web = WKWebView(frame: NSRect(x: 0, y: 0, width: 1200, height: 900), configuration: configuration)
    web.navigationDelegate = self
    // The window is off screen, where WebKit would stop drawing and the page would stall.
    web.setValue(false, forKey: "windowOcclusionDetectionEnabled")
    window = NSWindow(contentRect: web.frame, styleMask: [.borderless], backing: .buffered, defer: false)
    window.contentView = web
    window.setFrameOrigin(NSPoint(x: -5000, y: -5000))
    window.orderBack(nil)
    guard args.count > 3 else { return }

    controller.delegate = self
    let ours = try await WKWebExtension(appExtensionBundle: Bundle(url: URL(fileURLWithPath: args[2]))!)
    context = WKWebExtensionContext(for: ours)
    context.hasAccessToPrivateData = true // This browser saves nothing, so WebKit calls it private.
    // What the user does in Safari's settings.
    for permission in ours.requestedPermissions { context.setPermissionStatus(.grantedExplicitly, for: permission) }
    for pattern in ours.allRequestedMatchPatterns { context.setPermissionStatus(.grantedExplicitly, for: pattern) }
    try controller.load(context)
    controller.didOpenWindow(self)
    controller.didOpenTab(self)
    controller.didFocusWindow(self)
    try await context.loadBackgroundContent()
    for error in ours.errors + context.errors { say(["event": "extension error", "error": error.localizedDescription]) }
  }

  // Safari would start the extension's handler here. This does what that does.
  func webExtensionController(_ controller: WKWebExtensionController, sendMessage message: Any, toApplicationWithIdentifier: String?, for context: WKWebExtensionContext, replyHandler: @escaping (Any?, (any Error)?) -> Void) {
    DispatchQueue.global().async {
      let answer = Link.ask(message, in: args[3])
      DispatchQueue.main.async { replyHandler(answer ?? NSNull(), nil) }
    }
  }
  // Nothing shows the popup, but its page runs. On a busy Mac this can come before the page does.
  func webExtensionController(_ controller: WKWebExtensionController, presentActionPopup action: WKWebExtension.Action, for context: WKWebExtensionContext, completionHandler: @escaping ((any Error)?) -> Void) {
    // Closed again afterwards: one that is open is not presented a second time.
    let popup = action.popupWebView!
    Task { @MainActor in
      let isThere = { (try? await popup.evaluateJavaScript("typeof browser === 'object' && document.readyState === 'complete'")) as? Bool ?? false }
      while await !isThere() { try? await Task.sleep(for: .milliseconds(20)) }
      run(forPopup, in: popup) { action.closePopup() }
    }
    completionHandler(nil)
  }
  func webExtensionController(_ controller: WKWebExtensionController, openWindowsFor context: WKWebExtensionContext) -> [any WKWebExtensionWindow] { [self] }
  func webExtensionController(_ controller: WKWebExtensionController, focusedWindowFor context: WKWebExtensionContext) -> (any WKWebExtensionWindow)? { self }
  func tabs(for context: WKWebExtensionContext) -> [any WKWebExtensionTab] { [self] }
  func activeTab(for context: WKWebExtensionContext) -> (any WKWebExtensionTab)? { self }
  func window(for context: WKWebExtensionContext) -> (any WKWebExtensionWindow)? { self }
  func webView(for context: WKWebExtensionContext) -> WKWebView? { web }

  func webView(_ web: WKWebView, respondTo challenge: URLAuthenticationChallenge) async -> (URLSession.AuthChallengeDisposition, URLCredential?) {
    guard let trust = challenge.protectionSpace.serverTrust else { return (.performDefaultHandling, nil) }
    SecTrustSetAnchorCertificates(trust, [root] as CFArray)
    SecTrustSetAnchorCertificatesOnly(trust, false)
    return SecTrustEvaluateWithError(trust, nil) ? (.useCredential, URLCredential(trust: trust)) : (.performDefaultHandling, nil)
  }
  func webView(_ web: WKWebView, didFinish navigation: WKNavigation!) { say(["event": "loaded"]) }
  func webView(_ web: WKWebView, didFail navigation: WKNavigation!, withError error: Error) { say(["event": "failed", "error": error.localizedDescription]) }
  func webView(_ web: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) { say(["event": "failed", "error": error.localizedDescription]) }

  func obey(_ verb: String, _ rest: String) {
    switch verb {
    case "proxy": store.proxyConfigurations = [ProxyConfiguration(httpCONNECTProxy: .hostPort(host: "127.0.0.1", port: NWEndpoint.Port(rest)!))]
    case "go": web.load(URLRequest(url: URL(string: rest)!))
    case "popup":
      forPopup = rest
      context.performAction(for: self)
    default: run(rest, in: web)
    }
  }

  func run(_ code: String, in web: WKWebView, then finish: @escaping () -> Void = {}) {
    web.callAsyncJavaScript(code, arguments: [:], in: nil, in: .page) { result in
      finish()
      switch result {
      case .success(let value): say(["event": "value", "value": value is NSNull ? NSNull() : value])
      case .failure(let error): say(["event": "value", "error": "\(error)"])
      }
    }
  }
}

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let browser = Browser()
Task { @MainActor in
  do { try await browser.start() } catch { say(["event": "broken", "error": "\(error)"]); exit(1) }
  say(["event": "ready", "pid": ProcessInfo.processInfo.processIdentifier])
  Thread.detachNewThread {
    while let line = readLine() {
      let parts = line.split(separator: " ", maxSplits: 1).map(String.init)
      DispatchQueue.main.async { browser.obey(parts[0], parts[1]) }
    }
    exit(0)
  }
}
app.run()
