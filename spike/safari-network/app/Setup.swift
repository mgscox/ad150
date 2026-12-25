import AppKit
import NetworkExtension
import SwiftUI

/// Turning ad150 on and off. One button; macOS asks its own two questions on the way.
@MainActor @Observable final class Setup {
  enum State { case off, working(String), on }
  private(set) var state = State.off
  private(set) var problem: String?

  static func manager() async throws -> NETransparentProxyManager {
    try await NETransparentProxyManager.loadAllFromPreferences().first ?? NETransparentProxyManager()
  }

  func refresh() async {
    guard case .working = state else {
      let on = (try? await Self.manager())?.isEnabled == true
      state = on && Trust.given ? .on : .off
      return
    }
  }

  func turnOn() async {
    problem = nil
    do {
      state = .working("Allow ad150 to filter, when macOS asks")
      try await Self.start()
      state = .working("Approve this Mac's certificate with your password")
      try await Self.trust()
      state = .on
    } catch {
      state = .off
      problem = Self.explain(error)
    }
  }

  func turnOff() async {
    problem = nil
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
    // Only now that it is known to start. macOS then starts it again by itself, at login and
    // after this app is updated, and refuses connections until it has.
    manager.onDemandRules = [NEOnDemandRuleConnect()]
    manager.isOnDemandEnabled = true
    try await manager.saveToPreferences()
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

struct SetupView: View {
  @State private var setup = Setup()

  var body: some View {
    VStack(spacing: 16) {
      Image(systemName: isOn ? "checkmark.shield.fill" : "shield.lefthalf.filled")
        .font(.system(size: 52)).foregroundStyle(isOn ? AnyShapeStyle(.green) : AnyShapeStyle(.tint)).accessibilityHidden(true)
      Text(isOn ? "ad150 is on" : "Block ads in your browsers").font(.title2.bold())
      Text(detail).foregroundStyle(.secondary).multilineTextAlignment(.center).fixedSize(horizontal: false, vertical: true)
      if let problem = setup.problem {
        Label(problem, systemImage: "exclamationmark.triangle").font(.callout).fixedSize(horizontal: false, vertical: true)
      }
      switch setup.state {
      case .off: Button("Turn On") { Task { await setup.turnOn() } }.buttonStyle(.borderedProminent).controlSize(.large).keyboardShortcut(.defaultAction)
      case .working: ProgressView().controlSize(.small)
      case .on: Button("Turn Off") { Task { await setup.turnOff() } }.controlSize(.large)
      }
    }
    .padding(32).frame(width: 400)
    .task { while !Task.isCancelled { await setup.refresh(); try? await Task.sleep(for: .seconds(2)) } }
  }

  private var isOn: Bool { if case .on = setup.state { true } else { false } }
  private var detail: String {
    switch setup.state {
    case .off: "macOS will ask you two things: to let ad150 filter, and to trust a certificate made on this Mac. ad150 needs it to see the ads inside secure pages. Its key can't leave this Mac, and the banking, health and government sites it knows are left alone."
    case .working(let step): step
    case .on: "Ads and trackers are blocked in Safari, Chrome and Edge."
    }
  }
}
