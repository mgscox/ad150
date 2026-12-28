import Foundation

/// One side of a connection that macOS handed over. Tests stand in for macOS.
protocol Flow: AnyObject {
    /// Empty data means the app has finished sending.
    func read(_ done: @escaping (Data?, Error?) -> Void)
    func write(_ data: Data, _ done: @escaping (Error?) -> Void)
    func open(_ done: @escaping (Error?) -> Void)
    func finishWriting()
    func close(_ error: Error?)
}

/// The blocker's end of a connection. Everything happens on `queue`.
private final class Socket {
    private let socket: Int32
    private let reading: any DispatchSourceRead
    private let writing: any DispatchSourceWrite
    private var heard: ((Data?) -> Void)?
    private var unsent = Data()
    private var sent: ((Bool) -> Void)?
    private var closed = false

    init?(queue: DispatchQueue) {
        socket = ad150_connect()
        guard socket >= 0 else { return nil }
        _ = fcntl(socket, F_SETFL, fcntl(socket, F_GETFL) | O_NONBLOCK)
        var yes: Int32 = 1
        setsockopt(socket, SOL_SOCKET, SO_NOSIGPIPE, &yes, socklen_t(MemoryLayout.size(ofValue: yes)))
        reading = DispatchSource.makeReadSource(fileDescriptor: socket, queue: queue)
        writing = DispatchSource.makeWriteSource(fileDescriptor: socket, queue: queue)
        // Closed only when neither can still be looking at it.
        let (both, socket) = (DispatchGroup(), socket)
        for _ in 0..<2 { both.enter() }
        reading.setCancelHandler { both.leave() }
        writing.setCancelHandler { both.leave() }
        both.notify(queue: queue) { Darwin.close(socket) }
        reading.setEventHandler { [unowned self] in readable() }
        writing.setEventHandler { [unowned self] in writable() }
    }

    /// Nil once the blocker has closed its side.
    func receive(_ heard: @escaping (Data?) -> Void) {
        guard !closed else { return }
        self.heard = heard
        reading.resume()
    }

    /// False if the blocker is no longer listening.
    func send(_ data: Data, _ sent: @escaping (Bool) -> Void) {
        guard !closed else { return }
        (unsent, self.sent) = (data, sent)
        writing.resume()
    }

    func finishSending() {
        if !closed { shutdown(socket, SHUT_WR) }
    }

    func close() {
        guard !closed else { return }
        closed = true
        // A source that is waiting to be resumed cannot be cancelled.
        if heard == nil { reading.resume() }
        if sent == nil { writing.resume() }
        (heard, sent) = (nil, nil)
        reading.cancel()
        writing.cancel()
    }

    private func readable() {
        guard let heard else { return }
        var buffer = [UInt8](repeating: 0, count: 65536)
        let count = read(socket, &buffer, buffer.count)
        if count < 0, errno == EAGAIN || errno == EINTR { return }
        self.heard = nil
        reading.suspend()
        heard(count > 0 ? Data(buffer[..<count]) : nil)
    }

    private func writable() {
        guard let sent else { return }
        let count = unsent.withUnsafeBytes { write(socket, $0.baseAddress, $0.count) }
        if count < 0, errno == EAGAIN || errno == EINTR { return }
        if count > 0 { unsent = unsent.dropFirst(count) }
        guard count < 0 || unsent.isEmpty else { return }
        self.sent = nil
        writing.suspend()
        sent(count >= 0)
    }
}

/// Joins a flow to the blocker, which it speaks to as to a proxy.
final class Relay {
    private let flow: any Flow
    private let queue = DispatchQueue(label: "ad150.relay")
    private let socket: Socket
    private var ended = false

    init?(_ flow: any Flow) {
        guard let socket = Socket(queue: queue) else { return nil }
        (self.flow, self.socket) = (flow, socket)
    }

    /// Keeps itself alive until the connection ends. The blocker goes by the browser's name when it is
    /// ad150's extension that connects.
    func start(host: String, port: String, browser: String? = nil) {
        let name = host.contains(":") ? "[\(host)]" : host
        let from = browser.map { "Ad150-Browser: \($0)\r\n" } ?? ""
        let question = Data("CONNECT \(name):\(port) HTTP/1.1\r\nHost: \(name):\(port)\r\n\(from)\r\n".utf8)
        queue.async { self.send(question) { self.hearAnswer(Data()) } }
    }

    private func hearAnswer(_ soFar: Data) {
        socket.receive { data in
            guard let data else { return self.end(Failure.refused) }
            let heard = soFar + data
            guard let blank = heard.range(of: Data("\r\n\r\n".utf8)) else {
                return heard.count < 8192 ? self.hearAnswer(heard) : self.end(Failure.refused)
            }
            guard heard.starts(with: Data("HTTP/1.1 200".utf8)) else { return self.end(Failure.refused) }
            self.flow.open { error in
                self.queue.async {
                    if let error { return self.end(error) }
                    let early = Data(heard[blank.upperBound...])
                    if early.isEmpty { self.down() } else { self.deliver(early) }
                    self.up()
                }
            }
        }
    }

    private func up() {
        flow.read { data, error in
            self.queue.async {
                guard !self.ended else { return }
                if let error { return self.end(error) }
                // The app may finish sending and still be waiting for the rest.
                guard let data, !data.isEmpty else { return self.socket.finishSending() }
                self.send(data) { self.up() }
            }
        }
    }

    private func down() {
        socket.receive { data in
            if let data { return self.deliver(data) }
            self.flow.finishWriting()
            self.end(nil)
        }
    }

    private func deliver(_ data: Data) {
        flow.write(data) { error in
            self.queue.async { error == nil ? self.down() : self.end(error) }
        }
    }

    private func send(_ data: Data, then next: @escaping () -> Void) {
        guard !ended else { return }
        socket.send(data) { $0 ? next() : self.end(Failure.refused) }
    }

    private func end(_ error: Error?) {
        guard !ended else { return }
        ended = true
        flow.close(error)
        socket.close()
    }

    enum Failure: Error { case refused }
}
