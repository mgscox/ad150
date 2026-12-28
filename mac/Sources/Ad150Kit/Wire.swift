import Foundation

/// What the app asks of the network extension. That runs as root, outside any user's session, so
/// it cannot see the user's files, choices or trust: they come with the question. It serves one
/// user at a time, and gives any other no answer.
public enum Order: Codable, Equatable, Sendable {
    /// Answered with lines for `Report`, or nothing if the blocker is not running. Until it has
    /// been told that the user trusts the certificate, it leaves that user's browsers alone.
    case report(off: Set<String>, isTrusted: Bool, pageScripts: PageScripts = PageScripts())
    case updateLists
    /// The user's choice of lists, and the text of those that came from a file, by their ids.
    case readLists(ListChoices, texts: [String: Data])
    /// Answered with this Mac's certificate, as PEM.
    case certificate
    /// Before it is removed: it deletes the certificate, its key and the filter lists, and ends.
    case forget

    /// What macOS hands over when it starts the network extension: a `ListChoices`, as JSON.
    public static let listsAtStart = "lists"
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
    /// same name in the network extension's Info.plist. Each version has its own: an update starts
    /// while the old one still has its name, and would go without.
    public static let service: String = {
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String
        return "\(Shared.group).blocker.\(version ?? "")"
    }()

    /// For programs signed by the same developer. `parts` are what follows the app's identifier.
    public static func requirement(app: String, parts: [String]) -> String {
        let identifiers = parts.map { "identifier \"\(app)\($0)\"" }.joined(separator: " or ")
        let team = Shared.group.prefix { $0 != "." }
        return "anchor apple generic and certificate leaf[subject.OU] = \"\(team)\" and (\(identifiers))"
    }
}
