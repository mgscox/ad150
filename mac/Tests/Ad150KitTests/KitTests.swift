import Foundation
import Testing

@testable import Ad150Kit

@Test func readsWhatTheBlockerPrints() {
    let status =
        #"{"event":"status","blocked":3,"banners":2,"extensions":[{"browser":"Google Chrome","on":true,"ago":7}],"lists":[{"name":"easylist","updated":60},{"name":"x","updated":null}]}"#
    let lists = [
        FilterList(name: "easylist", updated: Date(timeIntervalSince1970: 60)),
        FilterList(name: "x", updated: nil),
    ]
    #expect(
        Report(line: status)
            == .status(
                blocked: 3, banners: 2, extensions: [Sighting(browser: "Google Chrome", on: true, ago: 7)],
                lists: lists))
    #expect(
        Report(line: #"{"event":"list not updated","list":"urlhaus","why":"x"}"#) == .listFailed("urlhaus"))
    #expect(Report(line: #"{"event":"lists checked"}"#) == .listsChecked)
    // Here "lists" holds plain names.
    #expect(Report(line: #"{"event":"lists updated","lists":["easylist"]}"#) == nil)
    #expect(Report(line: "not JSON") == nil)
}

@Test func knowsWhetherAnExtensionIsOn() {
    func isOn(_ last: Sighting?, before: Bool, isOpen: Bool, _ seconds: Int) -> Bool {
        Sighting.isOn(last, before: before, isOpen: isOpen, listeningFor: seconds)
    }
    let recent = Sighting(browser: "Google Chrome", on: true, ago: 30)
    let old = Sighting(browser: "Google Chrome", on: true, ago: 500)
    #expect(isOn(recent, before: false, isOpen: true, 40))
    #expect(!isOn(Sighting(browser: "Google Chrome", on: false, ago: 3), before: true, isOpen: true, 40))
    // Removed while the browser is open.
    #expect(!isOn(old, before: true, isOpen: true, 1000))
    // The browser is closed, or the blocker has only just started.
    #expect(isOn(old, before: true, isOpen: false, 1000))
    #expect(isOn(nil, before: true, isOpen: true, 10))
    #expect(!isOn(nil, before: false, isOpen: true, 10))
}

@Test func countsByDayAcrossRestarts() throws {
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = try #require(TimeZone(identifier: "Europe/London"))
    let monday = Date(timeIntervalSince1970: 1_798_200_000)
    let tuesday = monday.addingTimeInterval(24 * 60 * 60)
    var history = History()
    history.record(total: 5, at: monday, calendar: calendar)
    history.record(total: 7, at: tuesday, calendar: calendar)
    history.blockerStarted()
    history.record(total: 4, at: tuesday, calendar: calendar)
    #expect(history.days(3, to: tuesday, calendar: calendar).map(\.count) == [0, 5, 6])

    let saved = try JSONDecoder().decode(History.self, from: JSONEncoder().encode(history))
    #expect(saved.days(2, to: tuesday, calendar: calendar).map(\.count) == [5, 6])
}

@Test func forgetsOldDays() {
    var history = History()
    for day in 0..<40 {
        history.record(total: day + 1, at: Date(timeIntervalSince1970: Double(day) * 86400))
    }
    let end = Date(timeIntervalSince1970: 39 * 86400)
    #expect(history.days(40, to: end).filter { $0.count > 0 }.count == History.kept)
}
