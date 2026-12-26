import Foundation

/// ad150's extension in one browser, which refuses cookie banners there.
public struct Tidier: Equatable, Sendable, Identifiable {
    public enum State: Sendable { case on, off, unsupported }
    public var browser: String
    public var state: State
    public var id: String { browser }

    public init(browser: String, state: State) { (self.browser, self.state) = (browser, state) }
}

/// What an extension last told the blocker. Chrome's says that it is there every half minute.
public struct Sighting: Decodable, Equatable, Sendable {
    public var browser: String
    public var on: Bool
    /// In seconds.
    public var ago: Int

    static let silence = 120

    public init(browser: String, on: Bool, ago: Int) {
        (self.browser, self.on, self.ago) = (browser, on, ago)
    }

    /// Whether the extension is on. A browser that is closed says nothing, and neither has one
    /// had the chance when the blocker has only just started, so then it is as it was `before`.
    public static func isOn(_ last: Sighting?, before: Bool, isOpen: Bool, listeningFor seconds: Int) -> Bool
    {
        if let last, last.ago < silence { return last.on }
        return isOpen && seconds >= silence ? false : before
    }
}
