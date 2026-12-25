import Foundation
import Security

/// Which programs are browsers ad150 may serve, by their signatures.
final class Browsers {
  struct Browser: Decodable {
    let name: String
    /// The developer's team, or "Apple" for what comes with macOS.
    let team: String
    let identifiers: [String]
  }

  private let requirements: [SecRequirement]
  private let lock = NSLock()
  /// Checked already. macOS never gives a token out twice.
  private var known: [Data: Bool] = [:]

  init(_ browsers: [Browser]) throws {
    requirements = try browsers.map { browser in
      // Chrome and those built on it connect from a helper.
      let identifiers = browser.identifiers.flatMap { [$0, "\($0).helper"] }.map { "identifier \"\($0)\"" }.joined(separator: " or ")
      let signer = browser.team == "Apple" ? "anchor apple" : "anchor apple generic and certificate leaf[subject.OU] = \"\(browser.team)\""
      var requirement: SecRequirement?
      let status = SecRequirementCreateWithString("(\(identifiers)) and \(signer)" as CFString, [], &requirement)
      guard let requirement else { throw NSError(domain: NSOSStatusErrorDomain, code: Int(status)) }
      return requirement
    }
  }

  func include(_ token: Data) -> Bool {
    if let answer = lock.withLock({ known[token] }) { return answer }
    var code: SecCode?
    let found = SecCodeCopyGuestWithAttributes(nil, [kSecGuestAttributeAudit: token] as CFDictionary, [], &code)
    let answer = found == errSecSuccess && requirements.contains { SecCodeCheckValidity(code!, [], $0) == errSecSuccess }
    lock.withLock {
      if known.count > 1000 { known.removeAll() }
      known[token] = answer
    }
    return answer
  }
}
