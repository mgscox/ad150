import CryptoKit
import Foundation

/// The key of the certificate authority. It is made in the Secure Enclave, which signs with it
/// and never gives it up. What is kept in the file is locked to this Mac's Secure Enclave, and is
/// of no use to any other: a system extension has no keychain that could hold such a key.
enum RootKey {
    private nonisolated(unsafe) static var key: SecureEnclave.P256.Signing.PrivateKey?

    /// Finds the key, making it the first time. Gives its public half, 65 bytes.
    static func open(in folder: URL) throws -> Data {
        let file = folder.appending(path: "root.key")
        let found: SecureEnclave.P256.Signing.PrivateKey
        // Only a clear "there is none" may lead to a new key: the user would have to trust again.
        if FileManager.default.fileExists(atPath: file.path) {
            found = try .init(dataRepresentation: Data(contentsOf: file))
        } else {
            found = try make()
            try found.dataRepresentation.write(to: file, options: .atomic)
            try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
        }
        key = found
        return found.publicKey.x963Representation
    }

    /// For the blocker, which calls it from any thread.
    static let sign: ad150_sign = { message, length, signature, room in
        guard let key, let message, let signature,
            let made = try? key.signature(for: Data(bytes: message, count: length)).derRepresentation,
            made.count <= room
        else { return 0 }
        made.copyBytes(to: signature, count: made.count)
        return made.count
    }

    private static func make() throws -> SecureEnclave.P256.Signing.PrivateKey {
        var error: Unmanaged<CFError>?
        guard
            let access = SecAccessControlCreateWithFlags(
                nil, kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly, .privateKeyUsage, &error)
        else { throw error!.takeRetainedValue() }
        return try .init(accessControl: access)
    }
}
