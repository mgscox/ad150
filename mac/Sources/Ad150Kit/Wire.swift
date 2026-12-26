import Foundation

/// What the app asks of the network extension. That runs as root, outside any user's session, so
/// it cannot see the user's files, choices or trust: they come with the question.
public enum Order: Codable, Equatable, Sendable {
    /// Answered with lines for `Report`, or nothing if the blocker is not running. Until it has
    /// been told that the user trusts the certificate, it leaves that user's browsers alone.
    case report(off: Set<String>, isTrusted: Bool)
    case updateLists
    /// The user's choice of lists, and the text of those that came from a file, by their ids.
    case readLists(ListChoices, texts: [String: Data])
    /// Answered with this Mac's certificate, as PEM.
    case certificate
}

/// The network extension's end of the line.
@objc(Ad150Wire) public protocol Wire {
    /// From the app: an `Order`, as JSON.
    func tell(_ order: Data, reply: @escaping @Sendable (Data?) -> Void)
    /// From the Safari extension: a question for the blocker, and its answer, as JSON.
    func ask(_ question: Data, reply: @escaping @Sendable (Data?) -> Void)
}

public enum Line {
    /// macOS lets only programs of the group use a name that begins with it. build.sh puts the
    /// same name in the network extension's Info.plist.
    public static let service = "\(Shared.group).blocker"

    /// For programs signed by the same developer. `parts` are what follows the app's identifier.
    public static func requirement(app: String, parts: [String]) -> String {
        let identifiers = parts.map { "identifier \"\(app)\($0)\"" }.joined(separator: " or ")
        let team = Shared.group.prefix { $0 != "." }
        return "anchor apple generic and certificate leaf[subject.OU] = \"\(team)\" and (\(identifiers))"
    }
}
