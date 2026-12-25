import Foundation

extension FileHandle {
    /// Each line as soon as it is written, until the other end closes. The system's own
    /// `bytes.lines` reads one handle at a time, so a quiet one holds up all the others.
    public func linesAsTheyCome() -> AsyncStream<String> {
        let (chunks, more) = AsyncStream.makeStream(of: Data.self)
        readabilityHandler = { handle in
            let data = handle.availableData
            if data.isEmpty {
                handle.readabilityHandler = nil
                more.finish()
            } else {
                more.yield(data)
            }
        }
        return AsyncStream { lines in
            let task = Task {
                var rest = Data()
                for await chunk in chunks {
                    rest += chunk
                    while let end = rest.firstIndex(of: UInt8(ascii: "\n")) {
                        lines.yield(String(decoding: rest[..<end], as: UTF8.self))
                        rest = Data(rest[(end + 1)...])
                    }
                }
                lines.finish()
            }
            lines.onTermination = { _ in task.cancel() }
        }
    }
}
