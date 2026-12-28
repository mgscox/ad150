import Foundation

/// The user being served, and what they chose. One at a time, as there is one set of filter lists
/// and of counts. The app hangs up while someone else is using the Mac.
final class Served {
    static let shared = Served()
    private struct User {
        var id: uid_t
        var line: ObjectIdentifier
        var off: Set<String> = []
        var isTrusted = false
    }
    private let lock = NSLock()
    private var user: User?

    /// Whether it is this user's turn. It is if nobody else's app is on the line.
    func claim(_ id: uid_t, line: ObjectIdentifier) -> Bool {
        lock.withLock {
            guard let now = user else {
                user = User(id: id, line: line)
                return true
            }
            // A newer copy of the app takes over from an older one.
            if now.id == id { user?.line = line }
            return now.id == id
        }
    }

    func set(_ id: uid_t, off: Set<String>, isTrusted: Bool) {
        lock.withLock {
            guard user?.id == id else { return }
            user?.off = off
            user?.isTrusted = isTrusted
        }
    }

    /// The app has gone. A newer copy of it may be on another line by now.
    func forget(line: ObjectIdentifier) {
        lock.withLock { if user?.line == line { user = nil } }
    }

    /// Before the certificate is trusted, taking a browser's connections would only break them.
    func trusts(_ id: uid_t) -> Bool { lock.withLock { user?.id == id && user?.isTrusted == true } }

    func wants(_ browser: String, _ id: uid_t) -> Bool {
        lock.withLock { user.map { $0.id == id && $0.isTrusted && !$0.off.contains(browser) } ?? false }
    }
}

/// Lets in the app and the Safari extension, and nobody else.
final class Reception: NSObject, NSXPCListenerDelegate {
    static let shared = Reception()
    private let listener: NSXPCListener
    private let lock = NSLock()
    private var isOpen = false
    /// The blocker still has in memory what was deleted. macOS starts this program anew if need be.
    var end: @Sendable () -> Void = { exit(0) }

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
        let visitor = Visitor(user: user, line: id, reception: self)
        line.exportedObject = visitor
        line.invalidationHandler = { [self] in
            Served.shared.forget(line: id)
            if visitor.hasForgotten { end() }
        }
        line.resume()
        return true
    }
}

/// One program on the line.
private final class Visitor: NSObject, Wire {
    private let user: uid_t
    private let line: ObjectIdentifier
    private unowned let reception: Reception
    /// Ending waits until the app has hung up. It checks who answers, which takes a running program.
    private(set) var hasForgotten = false

    init(user: uid_t, line: ObjectIdentifier, reception: Reception) {
        (self.user, self.line, self.reception) = (user, line, reception)
    }

    func tell(_ order: Data, reply: @escaping @Sendable (Data?) -> Void) {
        guard let order = try? JSONDecoder().decode(Order.self, from: order) else { return reply(nil) }
        // The certificate is the Mac's, and so for everyone.
        guard order == .certificate || Served.shared.claim(user, line: line) else { return reply(nil) }
        switch order {
        case .report(let off, let isTrusted, let pageScripts):
            Served.shared.set(user, off: off, isTrusted: isTrusted)
            guard reception.isBlocking else { return reply(Data()) }
            if let choice = try? JSONEncoder().encode(pageScripts) {
                _ = ad150_choose_page_scripts(String(decoding: choice, as: UTF8.self))
            }
            var room = [UInt8](repeating: 0, count: 65536)
            let length = ad150_report(&room, room.count)
            reply(Data(room.prefix(length)))
        case .updateLists:
            ad150_update_lists()
            reply(Data())
        case .readLists(let choices, let texts):
            let isKept = (try? choices.keep(texts)) != nil
            if isKept { ad150_read_lists() }
            reply(isKept ? Data() : nil)
        case .certificate:
            reply(Shared.folder.flatMap { try? Data(contentsOf: $0.appending(path: "root.pem")) })
        case .forget:
            guard !reception.isBlocking, let folder = Shared.folder else { return reply(nil) }
            do {
                let files = FileManager.default
                for name in try files.contentsOfDirectory(atPath: folder.path) {
                    try files.removeItem(at: folder.appending(path: name))
                }
            } catch { return reply(nil) }
            hasForgotten = true
            reply(Data())
        }
    }

    /// Asks as the Safari extension of ad150 Lite does, which can reach the blocker itself.
    func ask(_ question: Data, reply: @escaping @Sendable (Data?) -> Void) {
        guard reception.isBlocking, Served.shared.trusts(user), let folder = Shared.folder,
            let question = try? JSONSerialization.jsonObject(with: question)
        else { return reply(nil) }
        DispatchQueue.global().async {
            let answer = Link.ask(question, in: folder.path)
            reply(
                answer.flatMap { try? JSONSerialization.data(withJSONObject: $0, options: .fragmentsAllowed) }
            )
        }
    }
}

extension ListChoices {
    /// Puts the lists where the blocker looks for them. `texts` are of those that came from a file.
    func keep(_ texts: [String: Data] = [:]) throws {
        // The blocker makes files with these names too, for lists that it fetches.
        guard own.allSatisfy(\.hasSafeName) else { throw CocoaError(.fileWriteInvalidFileName) }
        for list in own where list.address == nil {
            guard let copy = Self.copy(of: list), let text = texts[list.id] else { continue }
            try FileManager.default.createDirectory(
                at: copy.deletingLastPathComponent(), withIntermediateDirectories: true)
            try text.write(to: copy, options: .atomic)
        }
        try write()
    }
}
