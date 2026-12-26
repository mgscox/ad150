import AppKit
import NetworkExtension
import ServiceManagement
import SwiftUI

/// Turning ad150 on and off. One button; macOS asks its own two questions on the way.
@MainActor @Observable final class Setup {
  enum State: Equatable { case off, working(String), on }
  private(set) var state = State.off
  private(set) var problem: String?
  let installed = installedBrowsers()
  private(set) var switchedOff = SwitchedOff.read()
  var covered: [String] { installed.filter { !switchedOff.contains($0) } }

  func cover(_ browser: String, _ wanted: Bool) {
    var names = switchedOff
    if wanted { names.remove(browser) } else { names.insert(browser) }
    // The extension reads it at the next refresh.
    do { try SwitchedOff.write(names); switchedOff = names } catch { problem = Self.explain(error) }
  }

  private(set) var opensAtLogin = SMAppService.mainApp.status == .enabled
  private(set) var loginProblem: String?
  private static let loginChoice = "opensAtLogin"

  /// The user's own choice, which turning ad150 on then leaves alone.
  func openAtLogin(_ wanted: Bool) {
    UserDefaults.standard.set(wanted, forKey: Self.loginChoice)
    setLogin(wanted)
  }

  /// Without the app open, nothing starts the extension after a restart.
  private func openAtLoginUnlessRefused() {
    if UserDefaults.standard.object(forKey: Self.loginChoice) == nil { openAtLogin(true) }
  }

  private func setLogin(_ wanted: Bool) {
    loginProblem = nil
    do { if wanted { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() } } catch { loginProblem = error.localizedDescription }
    let status = SMAppService.mainApp.status
    if status == .requiresApproval { loginProblem = "Allow ad150 in System Settings › General › Login Items." }
    opensAtLogin = status == .enabled
  }

  /// Gives back both approvals. macOS may ask for the password again.
  func removeAll() async {
    problem = nil
    busy = true
    defer { busy = false }
    if opensAtLogin { setLogin(false) }
    UserDefaults.standard.removeObject(forKey: Self.loginChoice)
    do { try await Self.remove(); state = .off } catch { problem = Self.explain(error) }
  }
  /// While the user is answering macOS, what it reports is half done.
  private var busy = false

  static func manager() async throws -> NETransparentProxyManager {
    try await NETransparentProxyManager.loadAllFromPreferences().first ?? NETransparentProxyManager()
  }

  func refresh() async {
    guard !busy, let manager = try? await Self.manager() else { return }
    let wanted = manager.isEnabled && Trust.given
    if wanted { restart(manager) }
    let blocking = wanted ? await Self.isBlocking(manager) : false
    if !busy { state = blocking ? .on : wanted ? .working("Starting…") : .off }
  }

  /// Opening this app has macOS end the extension, then take five seconds to notice, with every
  /// new secure connection on the Mac waiting. Stopped, they go direct until `refresh` starts it.
  func opened() async {
    guard let manager = try? await Self.manager() else { return }
    if manager.isEnabled, Trust.given { openAtLoginUnlessRefused() }
    guard manager.connection.status == .connected else { return }
    manager.connection.stopVPNTunnel()
  }

  private var restarts = 0
  private var nextRestart = ContinuousClock.now

  /// Starts the extension again if it has stopped, as it does whenever this app is opened.
  /// Waits longer each time, up to a minute, in case it cannot stay up.
  private func restart(_ manager: NETransparentProxyManager) {
    let now = ContinuousClock.now
    if manager.connection.status == .connected, now > nextRestart + .seconds(60) { restarts = 0 }
    guard manager.connection.status == .disconnected, now >= nextRestart else { return }
    nextRestart = now + .seconds(min(1 << restarts, 60))
    restarts = min(restarts + 1, 6)
    try? manager.connection.startVPNTunnel()
  }

  /// Asks the extension, which also runs, letting everything through, when its blocker cannot.
  private static func isBlocking(_ manager: NETransparentProxyManager) async -> Bool {
    guard manager.connection.status == .connected, let session = manager.connection as? NETunnelProviderSession else { return false }
    return await withCheckedContinuation { told in
      do { try session.sendProviderMessage(Data()) { told.resume(returning: $0 == Data([1])) } } catch { told.resume(returning: false) }
    }
  }

  func turnOn() async {
    problem = nil
    busy = true
    defer { busy = false }
    do {
      state = .working("Allow ad150 to filter, when macOS asks")
      try await Self.start()
      state = .working("Approve this Mac's certificate with your password")
      try await Self.trust()
      openAtLoginUnlessRefused()
      state = .on
    } catch {
      state = .off
      problem = Self.explain(error)
    }
  }

  func turnOff() async {
    problem = nil
    busy = true
    defer { busy = false }
    do { try await Self.stop() } catch { problem = Self.explain(error) }
    state = .off
  }

  /// Switches the extension on. macOS asks the user the first time.
  static func start() async throws {
    let manager = try await manager()
    let settings = NETunnelProviderProtocol()
    settings.providerBundleIdentifier = "com.ad150.network-trial.Network"
    settings.serverAddress = "ad150 on this Mac"
    manager.protocolConfiguration = settings
    manager.localizedDescription = "ad150 network trial"
    manager.isEnabled = true
    // Never on demand: macOS would start the extension again by itself, but refuse every secure
    // connection on the Mac until it had. This way they go direct, and this app starts it.
    manager.isOnDemandEnabled = false
    try await manager.saveToPreferences()
    try await manager.loadFromPreferences()
    // Opening this app has macOS end the extension that was running, which can catch the new one.
    for _ in 0..<3 where manager.connection.status != .connected {
      for _ in 0..<50 where manager.connection.status == .disconnecting { try await Task.sleep(for: .milliseconds(200)) }
      try manager.connection.startVPNTunnel()
      for _ in 0..<25 where manager.connection.status != .connected { try await Task.sleep(for: .milliseconds(200)) }
    }
    guard manager.connection.status == .connected else {
      throw await withCheckedContinuation { told in manager.connection.fetchLastDisconnectError { told.resume(returning: $0 ?? Failure.didNotStart) } }
    }
  }

  static func stop() async throws {
    let manager = try await manager()
    guard manager.protocolConfiguration != nil else { return }
    manager.isOnDemandEnabled = false
    manager.isEnabled = false
    try await manager.saveToPreferences()
    manager.connection.stopVPNTunnel()
  }

  /// Has macOS ask the user to trust the certificate, for websites only.
  static func trust() async throws {
    if Trust.given { return }
    guard let certificate = Trust.certificate else { throw Failure.noCertificate }
    // Chrome looks for it among the certificates in the keychain.
    let added = SecItemAdd([kSecClass: kSecClassCertificate, kSecValueRef: certificate] as CFDictionary, nil)
    guard added == errSecSuccess || added == errSecDuplicateItem else { throw Failure.keychain(added) }
    let settings: [String: Any] = [kSecTrustSettingsPolicy: SecPolicyCreateSSL(true, nil), kSecTrustSettingsResult: SecTrustSettingsResult.trustRoot.rawValue]
    // It waits for the user, so not here.
    let status = await Task.detached { SecTrustSettingsSetTrustSettings(certificate, .user, settings as CFDictionary) }.value
    guard status == errSecSuccess else { throw status == errAuthorizationCanceled || status == errSecUserCanceled ? Failure.declined : Failure.keychain(status) }
  }

  /// Takes back everything the user agreed to.
  static func remove() async throws {
    try await stop()
    if let certificate = Trust.certificate {
      if Trust.given {
        let status = await Task.detached { SecTrustSettingsRemoveTrustSettings(certificate, .user) }.value
        guard status == errSecSuccess else { throw Failure.keychain(status) }
      }
      SecItemDelete([kSecClass: kSecClassCertificate, kSecMatchItemList: [certificate]] as CFDictionary)
    }
    for manager in try await NETransparentProxyManager.loadAllFromPreferences() { try await manager.removeFromPreferences() }
  }

  enum Failure: Error { case didNotStart, noCertificate, declined, keychain(OSStatus) }

  static func explain(_ error: Error) -> String {
    switch error {
    case Failure.declined: "The certificate wasn't approved, so ad150 is leaving your browsers alone. You can try again."
    case Failure.didNotStart, Failure.noCertificate: "ad150's filter didn't start. Try again."
    case Failure.keychain(let status): SecCopyErrorMessageString(status, nil) as String? ?? "macOS reported error \(status)."
    case let error as NEVPNError where error.code == .configurationReadWriteFailed: "ad150 needs your permission to filter. Try again, and choose Allow."
    default: error.localizedDescription
    }
  }
}

/// The browsers ad150 serves that are on this Mac.
@MainActor func installedBrowsers() -> [String] {
  guard let list = Bundle.main.url(forResource: "browsers", withExtension: "json"), let data = try? Data(contentsOf: list),
    let known = try? JSONDecoder().decode([Browser].self, from: data)
  else { return [] }
  return known.filter { $0.identifiers.contains { NSWorkspace.shared.urlForApplication(withBundleIdentifier: $0) != nil } }.map(\.name)
}

/// The button to press. The system's own turns grey whenever its window is not in front.
struct Primary: ButtonStyle {
  func makeBody(configuration: Configuration) -> some View {
    configuration.label.fontWeight(.semibold).foregroundStyle(.white)
      .padding(.horizontal, 24).padding(.vertical, 8)
      .background(Color(red: 0, green: 0.4, blue: 0.85), in: .capsule)
      .brightness(configuration.isPressed ? -0.1 : 0)
  }
}

struct SetupView: View {
  let setup: Setup
  let close: () -> Void

  var body: some View {
    VStack(spacing: 16) {
      Image(systemName: isOn ? "checkmark.shield.fill" : "shield.lefthalf.filled")
        .font(.system(size: 52)).foregroundStyle(isOn ? AnyShapeStyle(.green) : AnyShapeStyle(.tint)).accessibilityHidden(true)
      Text(isOn ? "ad150 is on" : "Block ads and trackers").font(.title2.bold())
      switch setup.state {
      case .off:
        Text("Stopped before they reach your browser.").foregroundStyle(.secondary)
        VStack(alignment: .leading, spacing: 8) {
          point("No browser extensions", "puzzlepiece.extension")
          point("Reads secure pages, only on this Mac", "lock.desktopcomputer")
          point("Skips known banking and health sites", "building.columns")
          point("macOS will ask for approval", "hand.raised")
        }
      case .working(let step): Text(step).foregroundStyle(.secondary).multilineTextAlignment(.center)
      case .on:
        Text(setup.covered.isEmpty ? "No browsers are switched on. Choose some in Settings." : "Blocking in \(setup.covered.formatted()).").multilineTextAlignment(.center)
        Text("Access ad150 via the system bar icon.").foregroundStyle(.secondary)
      }
      if let problem = setup.problem {
        Label(problem, systemImage: "exclamationmark.triangle").font(.callout).fixedSize(horizontal: false, vertical: true)
      }
      switch setup.state {
      case .off: Button("Turn On") { Task { await setup.turnOn() } }.buttonStyle(Primary()).keyboardShortcut(.defaultAction)
      case .working: ProgressView().controlSize(.small)
      case .on:
        HStack(spacing: 20) {
          Button("Turn Off") { Task { await setup.turnOff() } }.buttonStyle(.borderless)
          Button("Done", action: close).buttonStyle(Primary()).keyboardShortcut(.defaultAction)
        }
      }
    }
    .controlSize(.large).padding(32).frame(width: 360)
  }

  private var isOn: Bool { setup.state == .on }

  private func point(_ text: String, _ symbol: String) -> some View {
    HStack(spacing: 8) {
      Image(systemName: symbol).foregroundStyle(.tint).frame(width: 24).accessibilityHidden(true)
      Text(text)
    }
  }
}
