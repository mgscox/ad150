import Foundation
import Security

/// The key of the certificate authority. It is made in the Secure Enclave, which signs with
/// it and never gives it up. The keychain lets no other program find it.
enum RootKey {
    private static let tag = Data("ad150 root".utf8)
    private nonisolated(unsafe) static var key: SecKey?

    /// Finds the key, making it the first time. Gives its public half, 65 bytes.
    static func open() throws -> Data {
        let found = try find() ?? make()
        key = found
        guard let half = SecKeyCopyPublicKey(found),
            let bytes = SecKeyCopyExternalRepresentation(half, nil) as Data?, bytes.count == 65
        else { throw Failure.noPublicHalf }
        return bytes
    }

    /// For the blocker, which calls it from any thread.
    static let sign: ad150_sign = { message, length, signature, room in
        guard let key, let message, let signature,
            let made = SecKeyCreateSignature(
                key, .ecdsaSignatureMessageX962SHA256, Data(bytes: message, count: length) as CFData, nil)
                as Data?,
            made.count <= room
        else { return 0 }
        made.copyBytes(to: signature, count: made.count)
        return made.count
    }

    private static func find() throws -> SecKey? {
        let wanted: [CFString: Any] = [
            kSecClass: kSecClassKey, kSecAttrApplicationTag: tag,
            kSecAttrTokenID: kSecAttrTokenIDSecureEnclave,
            kSecUseDataProtectionKeychain: true, kSecReturnRef: true,
        ]
        var found: CFTypeRef?
        // Only a clear "there is none" may lead to a new key: the user would have to trust again.
        switch SecItemCopyMatching(wanted as CFDictionary, &found) {
        case errSecSuccess: return (found as! SecKey)
        case errSecItemNotFound: return nil
        case let status: throw Failure.keychain(status)
        }
    }

    private static func make() throws -> SecKey {
        var error: Unmanaged<CFError>?
        guard
            let access = SecAccessControlCreateWithFlags(
                nil, kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly, .privateKeyUsage, &error),
            let made = SecKeyCreateRandomKey(
                [
                    kSecAttrKeyType: kSecAttrKeyTypeECSECPrimeRandom, kSecAttrKeySizeInBits: 256,
                    kSecAttrTokenID: kSecAttrTokenIDSecureEnclave, kSecUseDataProtectionKeychain: true,
                    kSecPrivateKeyAttrs: [
                        kSecAttrIsPermanent: true, kSecAttrApplicationTag: tag, kSecAttrAccessControl: access,
                    ] as [CFString: Any],
                ] as [CFString: Any] as CFDictionary, &error)
        else { throw error!.takeRetainedValue() }
        return made
    }

    enum Failure: Error {
        case noPublicHalf
        case keychain(OSStatus)
    }
}
