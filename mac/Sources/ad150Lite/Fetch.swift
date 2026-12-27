import CAd150
import Foundation

/// Fetches the filter lists for the Rust code, over macOS's own HTTPS. macOS refuses plain HTTP, also
/// where a redirect leads.
nonisolated enum Fetch {
    private static let session: URLSession = {
        let settings = URLSessionConfiguration.ephemeral
        settings.httpAdditionalHeaders = ["User-Agent": "ad150"]
        settings.timeoutIntervalForResource = 120
        settings.urlCache = nil
        settings.httpCookieStorage = nil
        return URLSession(configuration: settings)
    }()

    /// Called on a thread of its own, which it holds until the list is there.
    static let list: ad150_fetch = { address, out, room in
        guard let address, let out, let url = URL(string: String(cString: address)), url.scheme == "https"
        else { return 0 }
        let isDone = DispatchSemaphore(value: 0)
        nonisolated(unsafe) let list = out
        nonisolated(unsafe) var length = 0
        // To a file first, so that one far too large never fills the memory.
        session.downloadTask(with: url) { file, response, _ in
            defer { isDone.signal() }
            guard let file, let response = response as? HTTPURLResponse, response.statusCode == 200,
                response.url?.scheme == "https",
                let size = try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize, size <= room,
                let text = try? Data(contentsOf: file)
            else { return }
            text.copyBytes(to: list, count: text.count)
            length = text.count
        }.resume()
        isDone.wait()
        return length
    }
}
