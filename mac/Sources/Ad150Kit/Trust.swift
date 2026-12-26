import Foundation
import Security

/// Whether the user has trusted this Mac's certificate for ad150.
public enum Trust {
    private static var file: URL? { Shared.folder?.appending(path: "root.pem") }

    /// The network extension's certificate, as it gave it to the app.
    public static var saved: Data? { file.flatMap { try? Data(contentsOf: $0) } }

    public static func save(_ certificate: Data) throws {
        guard let file else { throw CocoaError(.fileNoSuchFile) }
        try certificate.write(to: file, options: .atomic)
    }

    public static var certificate: SecCertificate? {
        guard let pem = saved.map({ String(decoding: $0, as: UTF8.self) }) else { return nil }
        let body = pem.split(separator: "\n").filter { !$0.hasPrefix("-----") }.joined()
        return Data(base64Encoded: body).flatMap { SecCertificateCreateWithData(nil, $0 as CFData) }
    }

    public static var given: Bool {
        var settings: CFArray?
        guard let certificate,
            SecTrustSettingsCopyTrustSettings(certificate, .user, &settings) == errSecSuccess,
            let settings = settings as? [[String: Any]]
        else { return false }
        let result = kSecTrustSettingsResult as String
        // No settings, or one without a result, means "trust". The user may also have chosen "never".
        return settings.isEmpty
            || settings.contains {
                ($0[result] as? NSNumber)?.uint32Value ?? 1 == SecTrustSettingsResult.trustRoot.rawValue
            }
    }
}
