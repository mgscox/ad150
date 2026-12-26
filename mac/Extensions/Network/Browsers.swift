import Foundation
import Security

/// Which programs are browsers ad150 may serve, by their signatures.
final class Browsers {
    private let requirements: [(name: String, requirement: SecRequirement)]
    private let lock = NSLock()
    /// Checked already: which browser each is, if any. macOS never gives a token out twice.
    private var known: [Data: String?] = [:]
    private var off: Set<String> = []

    init(_ browsers: [Browser]) throws {
        requirements = try browsers.map { browser in
            // Chrome and those built on it connect from a helper.
            let identifiers = browser.identifiers.flatMap { [$0, "\($0).helper"] }.map {
                "identifier \"\($0)\""
            }.joined(separator: " or ")
            let signer =
                browser.team == "Apple"
                ? "anchor apple"
                : "anchor apple generic and certificate leaf[subject.OU] = \"\(browser.team)\""
            var requirement: SecRequirement?
            let status = SecRequirementCreateWithString(
                "(\(identifiers)) and \(signer)" as CFString, [], &requirement)
            guard let requirement else { throw NSError(domain: NSOSStatusErrorDomain, code: Int(status)) }
            return (browser.name, requirement)
        }
    }

    func switchOff(_ names: Set<String>) { lock.withLock { off = names } }

    /// Whether it is one, even if switched off.
    func know(_ token: Data) -> Bool { name(token) != nil }

    func include(_ token: Data) -> Bool {
        guard let name = name(token) else { return false }
        return lock.withLock { !off.contains(name) }
    }

    private func name(_ token: Data) -> String? {
        if let answer = lock.withLock({ known[token] }) { return answer }
        var code: SecCode?
        let found = SecCodeCopyGuestWithAttributes(
            nil, [kSecGuestAttributeAudit: token] as CFDictionary, [], &code)
        let answer =
            found == errSecSuccess
            ? requirements.first { SecCodeCheckValidity(code!, [], $0.requirement) == errSecSuccess }?.name
            : nil
        lock.withLock {
            if known.count > 1000 { known.removeAll() }
            known.updateValue(answer, forKey: token)
        }
        return answer
    }
}
