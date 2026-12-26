import SafariServices

/// Safari starts this when its extension asks something.
class SafariWebExtensionHandler: NSObject, NSExtensionRequestHandling {
    func beginRequest(with context: NSExtensionContext) {
        let question = (context.inputItems.first as? NSExtensionItem)?.userInfo?[SFExtensionMessageKey]
        let answer = question.flatMap { question in Shared.folder.flatMap { Link.ask(question, in: $0.path) }
        }
        let reply = NSExtensionItem()
        reply.userInfo = [SFExtensionMessageKey: answer ?? NSNull()]
        context.completeRequest(returningItems: [reply])
    }
}
