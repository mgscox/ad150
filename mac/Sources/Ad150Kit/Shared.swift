import Foundation

/// The folder that the app and both its extensions may use.
public enum Shared {
    public static let group = Bundle.main.object(forInfoDictionaryKey: "Ad150Group") as! String
    /// Inside the one macOS makes, whose permissions are not ours to set.
    public static let folder: URL? = {
        guard
            let folder = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)?
                .appending(path: "blocker")
        else { return nil }
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }()
}
