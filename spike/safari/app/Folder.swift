import Foundation

extension Link {
  /// The real home folder. The sandbox reports its own instead.
  static let folder = String(cString: getpwuid(getuid()).pointee.pw_dir) + "/Library/Application Support/ad150-safari-trial"

  static func ask(_ question: Any) -> Any? { ask(question, in: folder) }
}
