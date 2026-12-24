import Foundation

/// Puts one question to the running ad150, over a socket only this user can open.
enum Link {
  /// The real home folder. The sandbox reports its own instead.
  static let folder = String(cString: getpwuid(getuid()).pointee.pw_dir) + "/Library/Application Support/ad150-safari-trial"

  /// Nil when ad150 is not there to answer.
  static func ask(_ question: Any, in folder: String = folder) -> Any? {
    guard var line = try? JSONSerialization.data(withJSONObject: question) else { return nil }
    line.append(10)
    let link = socket(AF_UNIX, SOCK_STREAM, 0)
    guard link >= 0 else { return nil }
    defer { close(link) }
    // ad150 may stop at any moment, and may be frozen when asked.
    var (yes, patience) = (Int32(1), timeval(tv_sec: 3, tv_usec: 0))
    setsockopt(link, SOL_SOCKET, SO_NOSIGPIPE, &yes, socklen_t(MemoryLayout.size(ofValue: yes)))
    setsockopt(link, SOL_SOCKET, SO_RCVTIMEO, &patience, socklen_t(MemoryLayout.size(ofValue: patience)))

    var address = sockaddr_un()
    address.sun_family = sa_family_t(AF_UNIX)
    let path = folder + "/control.sock"
    guard path.utf8.count < MemoryLayout.size(ofValue: address.sun_path) else { return nil }
    withUnsafeMutableBytes(of: &address.sun_path) { $0.copyBytes(from: path.utf8) }
    let joined = withUnsafePointer(to: &address) {
      $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(link, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) }
    }
    guard joined == 0 else { return nil }

    let file = FileHandle(fileDescriptor: link, closeOnDealloc: false)
    guard (try? file.write(contentsOf: line)) != nil else { return nil }
    var heard = Data()
    var buffer = [UInt8](repeating: 0, count: 65536)
    // The first line is a greeting, the second the answer.
    while heard.count(where: { $0 == 10 }) < 2 {
      let count = read(link, &buffer, buffer.count)
      guard count > 0 else { return nil }
      heard.append(contentsOf: buffer[..<count])
    }
    let reply = try? JSONSerialization.jsonObject(with: heard.split(separator: 10)[1]) as? [String: Any]
    return reply?["answer"]
  }
}
