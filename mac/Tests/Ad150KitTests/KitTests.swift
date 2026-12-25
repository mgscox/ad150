import Foundation
import Testing

@testable import Ad150Kit

@Test func readsWhatTheBlockerPrints() {
    let status =
        #"{"event":"status","blocked":3,"browsers":1,"lists":[{"name":"easylist","updated":60},{"name":"x","updated":null}]}"#
    let lists = [
        FilterList(name: "easylist", updated: Date(timeIntervalSince1970: 60)),
        FilterList(name: "x", updated: nil),
    ]
    #expect(Report(line: status) == .status(blocked: 3, browsers: 1, lists: lists))
    #expect(
        Report(line: #"{"event":"list not updated","list":"urlhaus","why":"x"}"#) == .listFailed("urlhaus"))
    #expect(Report(line: #"{"event":"lists checked"}"#) == .listsChecked)
    // Here "lists" holds plain names.
    #expect(Report(line: #"{"event":"lists updated","lists":["easylist"]}"#) == nil)
    #expect(Report(line: "not JSON") == nil)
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

@Test(.timeLimit(.minutes(1))) func readsOnePipeWhileAnotherIsQuiet() async {
    let (quiet, busy) = (Pipe(), Pipe())
    let waiting = Task { for await _ in quiet.fileHandleForReading.linesAsTheyCome() {} }
    var lines = busy.fileHandleForReading.linesAsTheyCome().makeAsyncIterator()
    busy.fileHandleForWriting.write(Data("one\ntw".utf8))
    #expect(await lines.next() == "one")
    busy.fileHandleForWriting.write(Data("o\n".utf8))
    #expect(await lines.next() == "two")
    try? busy.fileHandleForWriting.close()
    #expect(await lines.next() == nil)
    try? quiet.fileHandleForWriting.close()
    await waiting.value
}
