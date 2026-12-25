import Ad150Kit
import Foundation
import Observation

/// Runs the blocker, a separate program inside this app, and knows how it is doing.
@Observable final class Blocker {
    enum State: Equatable {
        case starting, waiting, blocking, paused
        case failed(String)
    }

    private(set) var state = State.paused
    private(set) var lists: [FilterList] = []
    private(set) var history: History
    private(set) var isUpdatingLists = false
    private(set) var failedLists: Set<String> = []

    @ObservationIgnored private var process: Process?
    @ObservationIgnored private var orders: FileHandle?
    @ObservationIgnored private var recentCrashes: [Date] = []
    @ObservationIgnored private let saves: Bool

    var isOn: Bool {
        switch state {
        case .paused, .failed: false
        default: true
        }
    }

    init() {
        saves = true
        let saved = UserDefaults.standard.data(forKey: "history")
        history = saved.flatMap { try? JSONDecoder().decode(History.self, from: $0) } ?? History()
    }

    /// For pictures of the app: made-up contents, and nothing runs.
    init(showing state: State, lists: [FilterList], history: History) {
        saves = false
        (self.state, self.lists, self.history) = (state, lists, history)
    }

    func start() {
        guard process == nil else { return }
        state = .starting
        guard let program = Bundle.main.url(forAuxiliaryExecutable: "ad150-app") else {
            state = .failed("Part of the app is missing. Install ad150 again.")
            return
        }
        let process = Process()
        let (input, output, errors) = (Pipe(), Pipe(), Pipe())
        process.executableURL = program
        process.arguments = ["--companion"]
        (process.standardInput, process.standardOutput, process.standardError) = (input, output, errors)
        do { try process.run() } catch {
            state = .failed(error.localizedDescription)
            return
        }
        self.process = process
        orders = input.fileHandleForWriting
        history.blockerStarted()

        let problem = Task { () -> String in
            var last = ""
            for await line in errors.fileHandleForReading.linesAsTheyCome() { last = line }
            return last
        }
        Task {
            for await line in output.fileHandleForReading.linesAsTheyCome() {
                if self.process === process, let report = Report(line: line) { take(report) }
            }
            // The output closes when the program ends, whatever the reason.
            let why = await problem.value
            if self.process === process { ended(why) }
        }
    }

    /// The browser goes straight to the internet as soon as the blocker is gone.
    func pause() {
        stop()
        state = .paused
    }

    func stop() {
        process?.terminate()
        forget()
    }

    func toggle() { isOn ? pause() : start() }

    func updateLists() {
        guard let orders, !isUpdatingLists else { return }
        failedLists = []
        isUpdatingLists = true
        try? orders.write(contentsOf: Data("update lists\n".utf8))
    }

    private func forget() {
        (process, orders) = (nil, nil)
        isUpdatingLists = false
    }

    private func take(_ report: Report) {
        switch report {
        case .status(let blocked, let browsers, let lists):
            state = browsers > 0 ? .blocking : .waiting
            // A list that arrives makes up for failing before.
            for list in lists where list.updated != self.lists.first(where: { $0.id == list.id })?.updated {
                failedLists.remove(list.name)
            }
            self.lists = lists
            history.record(total: blocked)
            if saves { UserDefaults.standard.set(try? JSONEncoder().encode(history), forKey: "history") }
        case .listFailed(let name): failedLists.insert(name)
        case .listsChecked: isUpdatingLists = false
        }
    }

    private func ended(_ why: String) {
        forget()
        if why.contains("AddrInUse") {
            state = .failed("Another copy of ad150 is already running. Quit it, then try again.")
            return
        }
        recentCrashes = recentCrashes.filter { $0.timeIntervalSinceNow > -60 } + [.now]
        guard recentCrashes.count <= 3 else {
            recentCrashes = []
            state = .failed("The blocker keeps stopping. Your browser still works, but ads aren’t blocked.")
            return
        }
        state = .starting
        Task {
            try? await Task.sleep(for: .seconds(1))
            if state == .starting { start() }
        }
    }
}
