import Ad150Kit
import Foundation

/// The app's line to the network extension.
final class Teller {
    private var line: NSXPCConnection?
    /// Whether it has had the user's lists on this line.
    private(set) var hasLists = false
    /// Whether it has reported on this line. Before that, its totals are not of this user's making.
    var hasReported = false

    /// The user's choice of lists. Where the files were is nobody else's business.
    static var choices: ListChoices {
        var choices = ListChoices.read()
        for index in choices.own.indices { choices.own[index].file = nil }
        return choices
    }

    /// Nil if the network extension did not answer.
    func tell(_ order: Order) async -> Data? {
        guard let order = try? JSONEncoder().encode(order) else { return nil }
        let line = line ?? open()
        return await withCheckedContinuation { told in
            let far = line.remoteObjectProxyWithErrorHandler { @Sendable _ in told.resume(returning: nil) }
            guard let wire = far as? any Wire else { return told.resume(returning: nil) }
            wire.tell(order) { @Sendable in told.resume(returning: $0) }
        }
    }

    /// Everything that the user chose, as the network extension cannot read it.
    func tellLists() async {
        let choices = Self.choices
        var texts: [String: Data] = [:]
        for list in choices.own where list.address == nil {
            guard let copy = ListChoices.copy(of: list) else { continue }
            texts[list.id] = try? Data(contentsOf: copy)
        }
        hasLists = await tell(.readLists(choices, texts: texts)) != nil
    }

    func hangUp() {
        line?.invalidate()
        (line, hasLists, hasReported) = (nil, false, false)
    }

    private func open() -> NSXPCConnection {
        let line = NSXPCConnection(machServiceName: Line.service)
        line.setCodeSigningRequirement(
            Line.requirement(app: Bundle.main.bundleIdentifier ?? "", parts: [".Network"]))
        line.remoteObjectInterface = NSXPCInterface(with: Wire.self)
        let id = ObjectIdentifier(line)
        let lost: @Sendable () -> Void = { [weak self] in
            Task { @MainActor in
                guard let self, let line = self.line, ObjectIdentifier(line) == id else { return }
                self.hangUp()
            }
        }
        (line.interruptionHandler, line.invalidationHandler) = (lost, lost)
        line.resume()
        self.line = line
        return line
    }
}
