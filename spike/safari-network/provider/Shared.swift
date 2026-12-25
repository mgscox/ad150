import Foundation

/// The folder that the app and both extensions may use.
enum Shared {
  static let group = Bundle.main.object(forInfoDictionaryKey: "Ad150Group") as! String
  /// Inside the one macOS makes, whose permissions are not ours to set.
  static let folder: URL? = {
    guard let folder = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)?.appending(path: "trial") else { return nil }
    try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    return folder
  }()
}
