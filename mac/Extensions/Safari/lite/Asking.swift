import Foundation

/// The blocker is in ad150 Lite itself, which runs as this user.
func ask(_ question: Any, _ done: @escaping (Any?) -> Void) {
    done(Shared.folder.flatMap { Link.ask(question, in: $0.path) })
}
