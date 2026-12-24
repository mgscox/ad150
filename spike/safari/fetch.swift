// Fetches pages as an ordinary Mac app would if the Mac used this rules file.
// Only this program uses it.   usage: fetch PAC_URL URL...
import Foundation

let settings = URLSessionConfiguration.ephemeral
settings.connectionProxyDictionary = [
  kCFNetworkProxiesProxyAutoConfigEnable as String: 1, kCFNetworkProxiesProxyAutoConfigURLString as String: CommandLine.arguments[1],
]
let session = URLSession(configuration: settings)
for address in CommandLine.arguments.dropFirst(2) {
  let began = Date()
  let result: String
  do {
    let (_, response) = try await session.data(from: URL(string: address)!)
    result = "status \((response as! HTTPURLResponse).statusCode)"
  } catch { result = "FAILED: \(error.localizedDescription)" }
  print(address, result, "\(Int(Date().timeIntervalSince(began) * 1000)) ms")
}
