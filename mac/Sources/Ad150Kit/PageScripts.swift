import Foundation

/// Whether ad150 puts scripts into pages, and where not. The blocker (`app/src/in_page.rs`) reads
/// the same JSON.
public struct PageScripts: Codable, Equatable, Sendable {
    public var on = true
    /// Sites whose pages are left alone, with everything under them.
    public var off: Set<String> = []

    public init() {}

    private static var file: URL? { Shared.folder?.appending(path: "page-scripts.json") }

    public static func read() -> PageScripts {
        guard let file, let data = try? Data(contentsOf: file) else { return PageScripts() }
        return (try? JSONDecoder().decode(PageScripts.self, from: data)) ?? PageScripts()
    }

    public func write() throws {
        guard let file = Self.file else { throw CocoaError(.fileNoSuchFile) }
        try JSONEncoder().encode(self).write(to: file, options: .atomic)
    }

    /// The site in what the user typed or pasted, which may be a whole address. Nil if there is none.
    public static func site(typed: String) -> String? {
        var text = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        if !text.contains("://") { text = "https://" + text }
        guard let url = URL(string: text), ["http", "https"].contains(url.scheme?.lowercased()),
            var host = url.host(percentEncoded: false)?.lowercased()
        else { return nil }
        if host.hasPrefix("www.") { host.removeFirst(4) }
        // As browsers send it: other alphabets are already spelt out in this one.
        return host.wholeMatch(of: #/([a-z0-9_-]+\.)+[a-z0-9-]+/#) != nil ? host : nil
    }
}
