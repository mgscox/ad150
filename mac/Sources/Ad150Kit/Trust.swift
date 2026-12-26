import Foundation
import Security

/// Whether the user has trusted this Mac's certificate for ad150.
public enum Trust {
    public static var certificate: SecCertificate? {
        guard let folder = Shared.folder,
            let pem = try? String(contentsOf: folder.appending(path: "root.pem"), encoding: .utf8)
        else { return nil }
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
