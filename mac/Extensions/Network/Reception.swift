import Foundation

/// The users whose app is running, and what they chose.
final class Users {
    static let shared = Users()
    private struct Choice {
        var line: ObjectIdentifier
        var off: Set<String>
        var isTrusted: Bool
    }
    private let lock = NSLock()
    private var choices: [uid_t: Choice] = [:]

    func set(_ user: uid_t, line: ObjectIdentifier, off: Set<String>, isTrusted: Bool) {
        lock.withLock { choices[user] = Choice(line: line, off: off, isTrusted: isTrusted) }
    }

    /// Their app has gone. A newer copy of it may be on another line by now.
    func forget(_ user: uid_t, line: ObjectIdentifier) {
        lock.withLock { if choices[user]?.line == line { choices[user] = nil } }
    }

    /// Before the certificate is trusted, taking a browser's connections would only break them.
    func trusts(_ user: uid_t) -> Bool { lock.withLock { choices[user]?.isTrusted == true } }

    func wants(_ browser: String, _ user: uid_t) -> Bool {
        lock.withLock { choices[user].map { $0.isTrusted && !$0.off.contains(browser) } ?? false }
    }
}

/// Lets in the app and the Safari extension, and nobody else.
final class Reception: NSObject, NSXPCListenerDelegate {
    static let shared = Reception()
    private let listener: NSXPCListener
    private let lock = NSLock()
    private var isOpen = false

    /// Tests bring a listener of their own.
    init(_ listener: NSXPCListener? = nil) {
        self.listener = listener ?? NSXPCListener(machServiceName: Line.service)
        super.init()
        if listener == nil, let own = Bundle.main.bundleIdentifier {
            let app = own.split(separator: ".").dropLast().joined(separator: ".")
            self.listener.setConnectionCodeSigningRequirement(
                Line.requirement(app: app, parts: ["", ".Safari"]))
        }
    }

    func open() {
        listener.delegate = self
        listener.resume()
    }

    /// While paused, this program may go on running, but has to act as if it did not.
    var isBlocking: Bool {
        get { lock.withLock { isOpen } }
        set { lock.withLock { isOpen = newValue } }
    }

    func listener(_ listener: NSXPCListener, shouldAcceptNewConnection line: NSXPCConnection) -> Bool {
        let (user, id) = (line.effectiveUserIdentifier, ObjectIdentifier(line))
        line.exportedInterface = NSXPCInterface(with: Wire.self)
        line.exportedObject = Visitor(user: user, line: id, reception: self)
        line.invalidationHandler = { Users.shared.forget(user, line: id) }
        line.resume()
        return true
    }
}

/// One program on the line.
private final class Visitor: NSObject, Wire {
    private let user: uid_t
    private let line: ObjectIdentifier
    private unowned let reception: Reception

    init(user: uid_t, line: ObjectIdentifier, reception: Reception) {
        (self.user, self.line, self.reception) = (user, line, reception)
    }

    func tell(_ order: Data, reply: @escaping @Sendable (Data?) -> Void) {
        guard let order = try? JSONDecoder().decode(Order.self, from: order) else { return reply(nil) }
        switch order {
        case .report(let off, let isTrusted):
            Users.shared.set(user, line: line, off: off, isTrusted: isTrusted)
            guard reception.isBlocking else { return reply(Data()) }
            var room = [UInt8](repeating: 0, count: 65536)
            let length = ad150_report(&room, room.count)
            reply(Data(room.prefix(length)))
        case .updateLists:
            ad150_update_lists()
            reply(Data())
        case .readLists(let choices, let texts):
            let isKept = (try? Self.keep(choices, texts)) != nil
            if isKept { ad150_read_lists() }
            reply(isKept ? Data() : nil)
        case .certificate:
            reply(Shared.folder.flatMap { try? Data(contentsOf: $0.appending(path: "root.pem")) })
        }
    }

    /// Asks as the Safari extension of ad150 Lite does, which can reach the blocker itself.
    func ask(_ question: Data, reply: @escaping @Sendable (Data?) -> Void) {
        guard reception.isBlocking, let folder = Shared.folder,
            let question = try? JSONSerialization.jsonObject(with: question)
        else { return reply(nil) }
        DispatchQueue.global().async {
            let answer = Link.ask(question, in: folder.path)
            reply(
                answer.flatMap { try? JSONSerialization.data(withJSONObject: $0, options: .fragmentsAllowed) }
            )
        }
    }

    /// Puts the lists where the blocker looks for them.
    private static func keep(_ choices: ListChoices, _ texts: [String: Data]) throws {
        for list in choices.own where list.address == nil {
            guard list.hasSafeName, let copy = ListChoices.copy(of: list) else {
                throw CocoaError(.fileWriteInvalidFileName)
            }
            guard let text = texts[list.id] else { continue }
            try FileManager.default.createDirectory(
                at: copy.deletingLastPathComponent(), withIntermediateDirectories: true)
            try text.write(to: copy, options: .atomic)
        }
        try choices.write()
    }
}
