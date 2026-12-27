import Foundation

/// How many requests were blocked, or cookie banners handled, on each day. Numbers only, never sites.
public struct History: Codable, Equatable, Sendable {
    public struct Day: Identifiable, Equatable, Sendable {
        public var date: Date
        public var count: Int
        public var id: Date { date }
    }

    static let kept = 30
    private var counts: [String: Int] = [:]
    /// The blocker counts from its own start, so only what it adds is new.
    private var lastTotal = 0

    enum CodingKeys: CodingKey { case counts }

    public init() {}

    /// What it had counted by then is not of this user's making, or is in here already.
    public mutating func blockerStarted(at total: Int = 0) { lastTotal = total }

    public mutating func record(total: Int, at now: Date = .now, calendar: Calendar = .current) {
        guard total != lastTotal else { return }
        counts[key(now, calendar), default: 0] += max(0, total - lastTotal)
        lastTotal = total
        for old in counts.keys.sorted().dropLast(Self.kept) { counts[old] = nil }
    }

    /// Oldest first, ending today.
    public func days(_ number: Int, to now: Date = .now, calendar: Calendar = .current) -> [Day] {
        let today = calendar.startOfDay(for: now)
        return (0..<number).reversed().compactMap { ago in
            calendar.date(byAdding: .day, value: -ago, to: today).map {
                Day(date: $0, count: counts[key($0, calendar)] ?? 0)
            }
        }
    }

    private func key(_ date: Date, _ calendar: Calendar) -> String {
        let parts = calendar.dateComponents([.year, .month, .day], from: date)
        return String(format: "%04d-%02d-%02d", parts.year ?? 0, parts.month ?? 0, parts.day ?? 0)
    }
}
