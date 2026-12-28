// Stands in for macOS: a proxy whose connections reach the relay as flows would.
//   usage: stand FOLDER [PORT]
import Foundation
import Network

final class Handed: Flow {
  let connection: NWConnection
  init(_ connection: NWConnection) { self.connection = connection }
  func read(_ done: @escaping (Data?, Error?) -> Void) {
    connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) { data, _, _, error in done(data ?? Data(), error) }
  }
  func write(_ data: Data, _ done: @escaping (Error?) -> Void) { connection.send(content: data, completion: .contentProcessed(done)) }
  func open(_ done: @escaping (Error?) -> Void) {
    connection.send(content: Data("HTTP/1.1 200 OK\r\n\r\n".utf8), completion: .contentProcessed(done))
  }
  func finishWriting() { connection.send(content: nil, contentContext: .finalMessage, isComplete: true, completion: .idempotent) }
  func close(_ error: Error?) { error == nil ? connection.send(content: nil, completion: .contentProcessed { _ in self.connection.cancel() }) : connection.forceCancel() }
}

setvbuf(stdout, nil, _IOLBF, 0)
guard ad150_start(CommandLine.arguments[1], nil, { _, _, _, _ in 0 }) == 0 else { exit(1) }
let options = NWParameters.tcp
options.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: CommandLine.arguments.count > 2 ? .init(CommandLine.arguments[2])! : .any)
let listener = try! NWListener(using: options)
listener.newConnectionHandler = { connection in
  connection.start(queue: .global())
  connection.receive(minimumIncompleteLength: 1, maximumLength: 8192) { data, _, _, _ in
    let line = String(decoding: data ?? Data(), as: UTF8.self).split(separator: " ")
    guard line.count > 1, line[0] == "CONNECT", let relay = Relay(Handed(connection)) else { return connection.forceCancel() }
    let parts = line[1].split(separator: ":")
    // The network extension says which browser it is, when that is ad150's extension in one.
    let browser = parts[0] == "192.0.2.150" ? "Brave" : nil
    relay.start(host: String(parts[0]), port: String(parts[1]), browser: browser)
  }
}
listener.stateUpdateHandler = { if $0 == .ready { print(#"{"event":"listening","port":\#(listener.port!.rawValue)}"#) } }
listener.start(queue: .main)
DispatchQueue.global().async {
  while let line = readLine() {
    // As the app tells the network extension: `choose {"on":true,"off":[]}`.
    if line.hasPrefix("choose ") {
      print(#"{"event":"chosen","wrong":\#(ad150_choose_page_scripts(String(line.dropFirst(7))))}"#)
      continue
    }
    var room = [UInt8](repeating: 0, count: 65536)
    let length = ad150_report(&room, room.count)
    print(String(decoding: room.prefix(length), as: UTF8.self))
  }
  exit(0)
}
dispatchMain()
