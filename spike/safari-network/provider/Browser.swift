import Foundation

/// One in browsers.json.
struct Browser: Decodable {
  let name: String
  /// The developer's team, or "Apple" for what comes with macOS.
  let team: String
  let identifiers: [String]
}

/// The names of the browsers the user has switched off. New ones start on.
enum SwitchedOff {
  private static var file: URL? { Shared.folder?.appending(path: "browsers-off.json") }

  static func read() -> Set<String> {
    guard let file, let data = try? Data(contentsOf: file) else { return [] }
    return (try? JSONDecoder().decode(Set<String>.self, from: data)) ?? []
  }

  static func write(_ names: Set<String>) throws {
    guard let file else { throw CocoaError(.fileNoSuchFile) }
    try JSONEncoder().encode(names).write(to: file, options: .atomic)
  }
}
