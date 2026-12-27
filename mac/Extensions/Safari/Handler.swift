import SafariServices

/// Safari starts this when its extension asks something.
class SafariWebExtensionHandler: NSObject, NSExtensionRequestHandling {
    func beginRequest(with context: NSExtensionContext) {
        let question = (context.inputItems.first as? NSExtensionItem)?.userInfo?[SFExtensionMessageKey]
        let finish = { (answer: Any?) in
            let reply = NSExtensionItem()
            reply.userInfo = [SFExtensionMessageKey: answer ?? NSNull()]
            context.completeRequest(returningItems: [reply])
        }
        guard let question else { return finish(nil) }
        ask(question, finish)
    }
}
