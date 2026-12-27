import Foundation

private let blocker = Blocker()

/// The line to the network extension, opened anew if macOS has ended it for good.
private final class Blocker: @unchecked Sendable {
    private let lock = NSLock()
    private var line: NSXPCConnection?

    func current() -> NSXPCConnection {
        lock.withLock {
            if let line { return line }
            let new = NSXPCConnection(machServiceName: Line.service)
            new.remoteObjectInterface = NSXPCInterface(with: Wire.self)
            new.invalidationHandler = { [weak self, weak new] in
                self?.lock.withLock { if self?.line === new { self?.line = nil } }
            }
            new.resume()
            line = new
            return new
        }
    }
}

/// The blocker is in the network extension, which runs as root and so has a folder of its own.
func ask(_ question: Any, _ done: @escaping (Any?) -> Void) {
    // It may stop at any moment, and may be frozen when asked. Only the first answer counts.
    let (lock, waiting) = (NSLock(), Waiting(done))
    let finish: @Sendable (Data?) -> Void = { data in
        guard let done = lock.withLock({ waiting.take() }) else { return }
        done(data.flatMap { try? JSONSerialization.jsonObject(with: $0, options: .fragmentsAllowed) })
    }
    guard let question = try? JSONSerialization.data(withJSONObject: question),
        let wire = blocker.current().remoteObjectProxyWithErrorHandler({ _ in finish(nil) }) as? Wire
    else { return finish(nil) }
    DispatchQueue.global().asyncAfter(deadline: .now() + 4) { finish(nil) }
    wire.ask(question, reply: finish)
}

private final class Waiting: @unchecked Sendable {
    private var done: ((Any?) -> Void)?
    init(_ done: @escaping (Any?) -> Void) { self.done = done }
    func take() -> ((Any?) -> Void)? {
        defer { done = nil }
        return done
    }
}
