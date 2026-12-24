import SafariServices

/// Safari starts this when the extension asks something.
class SafariWebExtensionHandler: NSObject, NSExtensionRequestHandling {
  func beginRequest(with context: NSExtensionContext) {
    let question = (context.inputItems.first as? NSExtensionItem)?.userInfo?[SFExtensionMessageKey]
    let reply = NSExtensionItem()
    reply.userInfo = [SFExtensionMessageKey: question.flatMap { Link.ask($0) } ?? NSNull()]
    context.completeRequest(returningItems: [reply])
  }
}
