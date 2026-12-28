// The app's and the Safari extension's line to the system extension, both ends in one program.
//   usage: wire FOLDER
import Foundation

/// In place of the real one, which is macOS's folder for the group.
enum Shared {
  static let group = "TEAM.com.ad150"
  static let folder: URL? = URL(filePath: CommandLine.arguments[1])
}

setvbuf(stdout, nil, _IOLBF, 0)
var failures = 0
func check(_ name: String, _ isRight: Bool) {
  print(isRight ? "ok" : "WRONG", name)
  if !isRight { failures += 1 }
}

let folder = Shared.folder!
let key = try RootKey.open(in: folder)
check("the key stays the same", try RootKey.open(in: folder) == key && key.count == 65)
check("only its owner can read the key's file", try FileManager.default.attributesOfItem(atPath: folder.path + "/root.key")[.posixPermissions] as? Int == 0o600)
guard key.withUnsafeBytes({ ad150_start(folder.path, $0.bindMemory(to: UInt8.self).baseAddress, RootKey.sign) }) == 0 else { fatalError("no blocker") }

let listener = NSXPCListener.anonymous()
let reception = Reception(listener)
reception.open()

final class Caller {
  let line: NSXPCConnection
  init() {
    line = NSXPCConnection(listenerEndpoint: listener.endpoint)
    line.remoteObjectInterface = NSXPCInterface(with: Wire.self)
    line.resume()
  }
  private func wait(_ send: (Wire, @escaping @Sendable (Data?) -> Void) -> Void) -> Data? {
    let (done, answer) = (DispatchSemaphore(value: 0), Answer())
    send(line.remoteObjectProxyWithErrorHandler { _ in done.signal() } as! Wire) { answer.data = $0; done.signal() }
    precondition(done.wait(timeout: .now() + 10) == .success, "no answer")
    return answer.data
  }
  func tell(_ order: Order) -> Data? { wait { $0.tell(try! JSONEncoder().encode(order), reply: $1) } }
  func raw(_ order: String) -> Data? { wait { $0.tell(Data(order.utf8), reply: $1) } }
  func ask(_ question: [String: Any]) -> [String: Any]? {
    wait { $0.ask(try! JSONSerialization.data(withJSONObject: question), reply: $1) }
      .flatMap { try? JSONSerialization.jsonObject(with: $0, options: .fragmentsAllowed) as? [String: Any] }
  }
}
final class Answer: @unchecked Sendable { var data: Data? }

let (me, app, users) = (getuid(), Caller(), Served.shared)
let page: [String: Any] = ["ask": "page", "url": "https://news.test/", "top": "https://news.test/"]

let pem = app.tell(.certificate).map { String(decoding: $0, as: UTF8.self) } ?? ""
check("gives the certificate", pem.hasPrefix("-----BEGIN CERTIFICATE"))
check("never gives the key", !pem.contains("PRIVATE"))
check("reports nothing while paused", app.tell(.report(off: [], isTrusted: false)) == Data())
check("answers no page while paused", app.ask(page) == nil)
reception.isBlocking = true
check("reports once running", String(decoding: app.tell(.report(off: [], isTrusted: false)) ?? Data(), as: UTF8.self).contains("\"blocked\""))
check("answers no page before the certificate is trusted", app.ask(page) == nil)
check("leaves browsers alone before the certificate is trusted", !users.wants("Safari", me) && !users.trusts(me))
_ = app.tell(.report(off: ["Google Chrome"], isTrusted: true))
check("answers a page", app.ask(page)?["hide"] as? [String] == [".promo"])
check("serves the browsers left on", users.wants("Safari", me) && !users.wants("Google Chrome", me))
check("serves no other user", !users.wants("Safari", me + 1) && !users.trusts(me + 1))
let elsewhere = NSObject()
check("has no turn for another user meanwhile", !users.claim(me + 1, line: ObjectIdentifier(elsewhere)))
users.set(me + 1, off: [], isTrusted: true)
check("takes no orders from another user", !users.trusts(me + 1) && !users.wants("Google Chrome", me))
check("ignores what it does not know", app.raw("{\"format\":{}}") == nil)

var scripts = PageScripts()
scripts.off = ["news.test"]
check("takes the choice about scripts in pages", app.tell(.report(off: ["Google Chrome"], isTrusted: true, pageScripts: scripts))?.isEmpty == false)

var choices = ListChoices()
let mine = OwnList(title: "Mine")
choices.own = [mine]
check("takes the user's lists", app.tell(.readLists(choices, texts: [mine.id: Data("||mine.test^\n".utf8)])) != nil)
check("keeps their text", (try? String(contentsOf: folder.appending(path: "lists/\(mine.id).txt"), encoding: .utf8)) == "||mine.test^\n")
check("keeps the choice", ListChoices.read() == choices)
var bad = mine
bad.id = "own-../../escaped"
choices.own = [bad]
check("refuses a name that leads elsewhere", app.tell(.readLists(choices, texts: [bad.id: Data("x".utf8)])) == nil)

bad.address = "https://lists.test/a.txt"
choices.own = [bad]
check("also for a list that it would fetch", app.tell(.readLists(choices, texts: [:])) == nil && ListChoices.read().own == [mine])

let newer = Caller()
_ = newer.tell(.report(off: [], isTrusted: true))
app.line.invalidate()
Thread.sleep(forTimeInterval: 0.5)
check("a newer copy of the app counts when the old one goes", users.wants("Google Chrome", me))
newer.line.invalidate()
for _ in 0..<50 where users.trusts(me) { Thread.sleep(forTimeInterval: 0.1) }
check("stops serving when the app has gone", !users.trusts(me))

check("then it is another user's turn", users.claim(me + 1, line: ObjectIdentifier(elsewhere)))
users.set(me + 1, off: [], isTrusted: true)
let waiting = Caller()
check("which this one waits for", waiting.tell(.report(off: [], isTrusted: true)) == nil && waiting.tell(.updateLists) == nil)
check("and cannot change the lists in", waiting.tell(.readLists(ListChoices(), texts: [:])) == nil && ListChoices.read().own == [mine])
check("nor get pages answered in", waiting.ask(page) == nil && !users.trusts(me))
check("but may have the certificate", waiting.tell(.certificate)?.isEmpty == false)
users.forget(line: ObjectIdentifier(elsewhere))
check("until the other has gone", waiting.tell(.report(off: [], isTrusted: true)) != nil && users.trusts(me))

let ended = DispatchSemaphore(value: 0)
reception.end = { ended.signal() }
check("forgets nothing while it is blocking", waiting.tell(.forget) == nil && FileManager.default.fileExists(atPath: folder.path + "/root.key"))
reception.isBlocking = false
check("says when it has forgotten", waiting.tell(.forget) != nil)
check("which leaves no key, certificate or lists", try FileManager.default.contentsOfDirectory(atPath: folder.path).isEmpty)
check("stays until the app has heard it", ended.wait(timeout: .now() + 1) == .timedOut)
waiting.line.invalidate()
check("and then ends", ended.wait(timeout: .now() + 5) == .success)
print("done")
exit(failures == 0 ? 0 : 1)
