import Foundation

/// One line of what the blocker (`app/src/network_extension.rs`) reports.
public enum Report: Equatable, Sendable {
    case status(blocked: Int, banners: Int, extensions: [Sighting], lists: [FilterList])
    case listFailed(String)
    case listsChecked

    /// Nil for lines the app has no use for.
    public init?(line: String) {
        struct Line: Decodable {
            var event: String
            var blocked: Int?
            var banners: Int?
            var extensions: [Sighting]?
            var lists: [FilterList]?
            var list: String?
        }
        struct Kind: Decodable { var event: String }
        let data = Data(line.utf8)
        // Another event may use the same names for other things, so look at the kind first.
        guard let kind = try? JSONDecoder().decode(Kind.self, from: data),
            ["status", "list not updated", "lists checked"].contains(kind.event),
            let line = try? JSONDecoder().decode(Line.self, from: data)
        else { return nil }
        switch line.event {
        case "status":
            self = .status(
                blocked: line.blocked ?? 0, banners: line.banners ?? 0, extensions: line.extensions ?? [],
                lists: line.lists ?? [])
        case "list not updated": self = .listFailed(line.list ?? "")
        default: self = .listsChecked
        }
    }
}

public struct FilterList: Decodable, Equatable, Sendable, Identifiable {
    public var name: String
    /// When it was last known to be current. Nil if it never arrived.
    public var updated: Date?
    public var id: String { name }

    public init(name: String, updated: Date?) {
        (self.name, self.updated) = (name, updated)
    }

    enum CodingKeys: CodingKey { case name, updated }

    public init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        name = try values.decode(String.self, forKey: .name)
        updated = try values.decodeIfPresent(Double.self, forKey: .updated).map(
            Date.init(timeIntervalSince1970:))
    }

    public var title: String {
        switch name {
        case "easylist": "EasyList"
        case "easyprivacy": "EasyPrivacy"
        case "urlhaus": "URLhaus malicious sites"
        case "ublock-filters": "uBlock filters"
        case "ublock-privacy": "uBlock privacy"
        case "ublock-unbreak": "uBlock unbreak"
        case "ublock-quick-fixes": "uBlock quick fixes"
        case "ublock-badware": "uBlock badware risks"
        case "peter-lowe": "Peter Lowe’s ad servers"
        default: name
        }
    }
}
