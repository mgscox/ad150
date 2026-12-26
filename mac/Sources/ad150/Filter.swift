import Ad150Kit
@preconcurrency import NetworkExtension

/// What macOS has to agree to: the network extension, and trust in this Mac's certificate.
enum Filter {
    enum Failure: Error {
        case didNotStart, noCertificate, declined
        case keychain(OSStatus)
    }

    /// Nil until the user has first turned ad150 on.
    static func saved() async throws -> NETransparentProxyManager? {
        try await NETransparentProxyManager.loadAllFromPreferences().first
    }

    /// macOS asks the user the first time.
    static func switchOn() async throws {
        let manager = try await saved() ?? NETransparentProxyManager()
        let settings = NETunnelProviderProtocol()
        settings.providerBundleIdentifier = "\(Bundle.main.bundleIdentifier ?? "").Network"
        settings.serverAddress = "ad150 on this Mac"
        manager.protocolConfiguration = settings
        manager.localizedDescription = "ad150"
        manager.isEnabled = true
        // Never on demand: macOS would start the extension again by itself, but refuse every
        // secure connection on the Mac until it had. This way they go direct, and the app starts it.
        manager.isOnDemandEnabled = false
        try await manager.saveToPreferences()
        try await manager.loadFromPreferences()
        let connection = manager.connection
        // The first start after installing can fail.
        for _ in 0..<3 where connection.status != .connected {
            for _ in 0..<50 where connection.status == .disconnecting {
                try await Task.sleep(for: .milliseconds(200))
            }
            try connection.startVPNTunnel()
            for _ in 0..<25 where connection.status != .connected {
                try await Task.sleep(for: .milliseconds(200))
            }
        }
        guard connection.status == .connected else {
            throw await withCheckedContinuation { told in
                connection.fetchLastDisconnectError { @Sendable in
                    told.resume(returning: $0 ?? Failure.didNotStart)
                }
            }
        }
    }

    static func switchOff() async throws {
        guard let manager = try await saved() else { return }
        manager.isEnabled = false
        try await manager.saveToPreferences()
        manager.connection.stopVPNTunnel()
    }

    /// Nil if the extension did not answer.
    static func ask(_ order: Order, _ connection: NEVPNConnection) async -> Data? {
        guard connection.status == .connected, let session = connection as? NETunnelProviderSession else {
            return nil
        }
        return await withCheckedContinuation { told in
            do {
                try session.sendProviderMessage(Data(order.rawValue.utf8)) { @Sendable in
                    told.resume(returning: $0)
                }
            } catch { told.resume(returning: nil) }
        }
    }

    /// Has macOS ask the user to trust the certificate, for websites only.
    static func trust() async throws {
        if Trust.given { return }
        guard let certificate = Trust.certificate else { throw Failure.noCertificate }
        // Chrome looks for it among the certificates in the keychain.
        let added = SecItemAdd(
            [kSecClass: kSecClassCertificate, kSecValueRef: certificate] as CFDictionary, nil)
        guard added == errSecSuccess || added == errSecDuplicateItem else { throw Failure.keychain(added) }
        // It waits for the user, so not on the main thread.
        let status = await Task.detached {
            let settings: [String: Any] = [
                kSecTrustSettingsPolicy: SecPolicyCreateSSL(true, nil),
                kSecTrustSettingsResult: SecTrustSettingsResult.trustRoot.rawValue,
            ]
            return SecTrustSettingsSetTrustSettings(certificate, .user, settings as CFDictionary)
        }.value
        switch status {
        case errSecSuccess: break
        case errAuthorizationCanceled, errSecUserCanceled: throw Failure.declined
        default: throw Failure.keychain(status)
        }
    }

    /// Takes back everything the user agreed to. macOS may ask for the password.
    static func remove() async throws {
        try await switchOff()
        if let certificate = Trust.certificate {
            if Trust.given {
                let status = await Task.detached {
                    SecTrustSettingsRemoveTrustSettings(certificate, .user)
                }.value
                guard status == errSecSuccess else {
                    throw status == errAuthorizationCanceled || status == errSecUserCanceled
                        ? Failure.declined : Failure.keychain(status)
                }
            }
            SecItemDelete(
                [kSecClass: kSecClassCertificate, kSecMatchItemList: [certificate]] as CFDictionary)
        }
        for manager in try await NETransparentProxyManager.loadAllFromPreferences() {
            try await manager.removeFromPreferences()
        }
    }

    static func explain(_ error: any Error) -> String {
        switch error {
        case Failure.declined: "macOS wasn’t given permission to change the certificate."
        case Failure.didNotStart, Failure.noCertificate: "The filter didn’t start."
        case Failure.keychain(let status):
            SecCopyErrorMessageString(status, nil) as String? ?? "macOS reported error \(status)."
        case let error as NEVPNError where error.code == .configurationReadWriteFailed:
            "ad150 needs your permission to filter. Try again, and choose Allow."
        case let error as NSError where error.domain == NEVPNConnectionErrorDomain:
            "macOS couldn’t start the filter. If trying again doesn’t help, restart your Mac."
        default: error.localizedDescription
        }
    }
}
