import Foundation

/// One in browsers.json.
public struct Browser: Decodable, Sendable {
    public var name: String
    /// The developer's team, or "Apple" for what comes with macOS.
    public var team: String
    public var identifiers: [String]

    public init(name: String, team: String, identifiers: [String]) {
        (self.name, self.team, self.identifiers) = (name, team, identifiers)
    }

    /// Those ad150 can filter. The app and its network extension each carry the list.
    public static func all() throws -> [Browser] {
        guard let file = Bundle.main.url(forResource: "browsers", withExtension: "json") else {
            throw CocoaError(.fileNoSuchFile)
        }
        return try JSONDecoder().decode([Browser].self, from: Data(contentsOf: file))
    }
}

/// The names of the browsers the user has switched off. New ones start on.
public enum SwitchedOff {
    private static var file: URL? { Shared.folder?.appending(path: "browsers-off.json") }

    public static func read() -> Set<String> {
        guard let file, let data = try? Data(contentsOf: file) else { return [] }
        return (try? JSONDecoder().decode(Set<String>.self, from: data)) ?? []
    }

    public static func write(_ names: Set<String>) throws {
        guard let file else { throw CocoaError(.fileNoSuchFile) }
        try JSONEncoder().encode(names).write(to: file, options: .atomic)
    }
}

/// What the app asks of the network extension.
public enum Order: String, Sendable {
    /// Read the user's choice of browsers again, and answer with lines for `Report`. An empty
    /// answer means that the blocker is not running.
    case report
    case updateLists
    /// Read the user's choice of lists again.
    case readLists
}
