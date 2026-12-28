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
    #expect(Report(line: #"{"event":"rules left out","count":12}"#) == .rulesLeftOut(12))
    #expect(Report(line: #"{"event":"rules refused","why":"x"}"#) == .rulesLoaded(false))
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
    // Resumed, the same blocker still has its old total.
    history.blockerStarted(at: 4)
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

@Test func readsTheAddressOfAList() {
    func address(_ typed: String) -> String? { OwnList(typed: typed)?.address }
    #expect(address(" https://a.test/x.txt\n") == "https://a.test/x.txt")
    #expect(address("http://a.test/x.txt") == "https://a.test/x.txt")
    #expect(address("a.test/x.txt") == "https://a.test/x.txt")
    for typed in ["", "not one", "ftp://a.test/x", "file:///etc/hosts", "https://"] {
        #expect(address(typed) == nil, "\(typed)")
    }
    #expect(OwnList(typed: "a.test/lists/ads.txt")?.title == "ads")
    #expect(OwnList(typed: "a.test")?.title == "a.test")
}

@Test func knowsAListFromOtherFiles() {
    func isList(_ text: String) -> Bool { ListChoices.isList(Data(text.utf8)) }
    #expect(isList("! mine\n||ads.test^"))
    #expect(!isList(" \n") && !isList("<!doctype html>") && !isList("a\0b"))
    #expect(!ListChoices.isList(Data([0x89, 0x50, 0x4E, 0x47, 0xFF])))
}

@Test func writesChoicesAsTheBlockerReadsThem() throws {
    var choices = ListChoices()
    choices.off = ["easylist"]
    choices.own = [OwnList(title: "x", address: "https://a.test/x")]
    let written = try JSONSerialization.jsonObject(with: JSONEncoder().encode(choices)) as? [String: Any]
    #expect(written?["off"] as? [String] == ["easylist"])
    let own = try #require((written?["own"] as? [[String: Any]])?.first)
    #expect((own["id"] as? String)?.hasPrefix("own-") == true)
    #expect(own["address"] as? String == "https://a.test/x")
}

@Test func readsTheSiteInWhatIsTyped() {
    func site(_ typed: String) -> String? { PageScripts.site(typed: typed) }
    #expect(site(" https://www.YouTube.com/watch?v=a\n") == "youtube.com")
    #expect(site("m.a.test") == "m.a.test")
    #expect(site("a.test:8080/x") == "a.test")
    #expect(site("bücher.example") == "xn--bcher-kva.example")
    for typed in ["", "not one", "localhost", "www.com", "ftp://a.test", "https://", "a..test", "[::1]"] {
        #expect(site(typed) == nil, "\(typed)")
    }
}

@Test func writesPageScriptsAsTheBlockerReadsThem() throws {
    var scripts = PageScripts()
    scripts.off = ["a.test"]
    let written = try JSONSerialization.jsonObject(with: JSONEncoder().encode(scripts)) as? [String: Any]
    #expect(written?["on"] as? Bool == true)
    #expect(written?["off"] as? [String] == ["a.test"])
}

@Test func keepsTheUsersOwnListsWhenRemoved() throws {
    let files = FileManager.default
    let folder = files.temporaryDirectory.appending(path: UUID().uuidString)
    defer { try? files.removeItem(at: folder) }
    try files.createDirectory(at: folder.appending(path: "lists"), withIntermediateDirectories: true)
    for name in [
        "root.pem", "lists.json", "browsers-off.json", "page-scripts.json", "lists/easylist.txt",
        "lists/own-1.txt",
    ] {
        try Data().write(to: folder.appending(path: name))
    }
    Shared.deleteDownloads(in: folder)
    let left = try files.subpathsOfDirectory(atPath: folder.path)
    #expect(
        Set(left) == ["lists.json", "browsers-off.json", "page-scripts.json", "lists", "lists/own-1.txt"])
}
