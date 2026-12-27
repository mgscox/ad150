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

    /// Deletes what came from the blocker. The user's choices stay, and the lists they added.
    public static func deleteDownloads(in folder: URL? = folder) {
        guard let folder else { return }
        let files = FileManager.default
        for name in ["root.pem", "blocker.log", "control.sock"] {
            try? files.removeItem(at: folder.appending(path: name))
        }
        let lists = folder.appending(path: "lists")
        for name in (try? files.contentsOfDirectory(atPath: lists.path)) ?? [] where !name.hasPrefix("own-") {
            try? files.removeItem(at: lists.appending(path: name))
        }
    }
}
