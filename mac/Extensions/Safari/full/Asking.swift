import Foundation

private let line: NSXPCConnection = {
    let line = NSXPCConnection(machServiceName: Line.service)
    line.remoteObjectInterface = NSXPCInterface(with: Wire.self)
    line.resume()
    return line
}()

/// The blocker is in the network extension, which runs as root and so has a folder of its own.
func ask(_ question: Any, _ done: @escaping (Any?) -> Void) {
    // It may stop at any moment, and may be frozen when asked. Only the first answer counts.
    let (lock, waiting) = (NSLock(), Waiting(done))
    let finish: @Sendable (Data?) -> Void = { data in
        guard let done = lock.withLock({ waiting.take() }) else { return }
        done(data.flatMap { try? JSONSerialization.jsonObject(with: $0, options: .fragmentsAllowed) })
    }
    guard let question = try? JSONSerialization.data(withJSONObject: question),
        let blocker = line.remoteObjectProxyWithErrorHandler({ _ in finish(nil) }) as? Wire
    else { return finish(nil) }
    DispatchQueue.global().asyncAfter(deadline: .now() + 4) { finish(nil) }
    blocker.ask(question, reply: finish)
}

private final class Waiting: @unchecked Sendable {
    private var done: ((Any?) -> Void)?
    init(_ done: @escaping (Any?) -> Void) { self.done = done }
    func take() -> ((Any?) -> Void)? {
        defer { done = nil }
        return done
    }
}
