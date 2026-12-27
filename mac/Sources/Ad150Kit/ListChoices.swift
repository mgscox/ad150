import Foundation

/// A filter list the user has added.
public struct OwnList: Codable, Equatable, Sendable, Identifiable {
    /// Begins with "own-". The blocker keeps its copy under this name.
    public var id: String
    public var title: String
    /// Nil for one from a file.
    public var address: String?
    /// Finds the file again, if it was moved, and lets the app read it.
    public var file: Data?

    public init(title: String, address: String? = nil, file: Data? = nil) {
        id = "own-\(UUID().uuidString.lowercased())"
        (self.title, self.address, self.file) = (title, address, file)
    }

    /// Whether the id is one that this makes, and so can be the name of a file.
    public var hasSafeName: Bool { id.wholeMatch(of: #/own-[0-9a-f-]+/#) != nil }

    /// Nil if what the user typed is not a web address. The blocker fetches over HTTPS only.
    public init?(typed: String) {
        var text = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        if let scheme = text.range(of: "http://", options: [.anchored, .caseInsensitive]) {
            text.replaceSubrange(scheme, with: "https://")
        }
        if !text.contains("://") { text = "https://" + text }
        guard let url = URL(string: text), url.scheme?.lowercased() == "https",
            let host = url.host(), host.contains(".")
        else { return nil }
        let name = url.deletingPathExtension().lastPathComponent
        self.init(title: name.isEmpty || name == "/" ? host : name, address: url.absoluteString)
    }
}

/// Which filter lists the user wants. The blocker (`app/src/lists.rs`) reads the same file.
public struct ListChoices: Codable, Equatable, Sendable {
    /// By name. New ones start on.
    public var off: Set<String> = []
    public var own: [OwnList] = []

    public init() {}

    private static var file: URL? { Shared.folder?.appending(path: "lists.json") }

    /// Where the blocker looks for its copy of a list.
    public static func copy(of list: OwnList) -> URL? {
        Shared.folder?.appending(path: "lists/\(list.id).txt")
    }

    public static func read() -> ListChoices {
        guard let file, let data = try? Data(contentsOf: file) else { return ListChoices() }
        return (try? JSONDecoder().decode(ListChoices.self, from: data)) ?? ListChoices()
    }

    public func write() throws {
        guard let file = Self.file else { throw CocoaError(.fileNoSuchFile) }
        try JSONEncoder().encode(self).write(to: file, options: .atomic)
    }

    /// Whether a file could be a filter list. A web page or a picture is not.
    public static func isList(_ data: Data) -> Bool {
        guard data.count <= 20 * 1024 * 1024, let text = String(data: data, encoding: .utf8) else {
            return false
        }
        let start = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return !start.isEmpty && !start.hasPrefix("<") && !text.contains("\0")
    }
}
