import NetworkExtension
import OSLog

private let log = Logger(subsystem: "com.ad150.mac", category: "provider")

/// macOS gives this every new web connection on the Mac. It takes the browsers' and declines
/// the rest, which then go direct as if ad150 were not here.
final class Provider: NETransparentProxyProvider {
    /// As in app/src/extension.rs.
    private static let extensionAddress = "192.0.2.150"
    /// None if the blocker did not start.
    private var browsers: Browsers?
    /// Brings its own trust in the certificate. Only while logging for tests.
    private var testBrowser: Browsers?
    private var neverDecrypt: [String] = []
    private var verbose: Bool { testBrowser != nil }

    /// Never fails, so that a broken blocker is not started over and over. If it cannot start,
    /// this runs without it and declines every connection, which then go direct.
    override func startProxy(options: [String: Any]?) async throws {
        let settings = NETransparentProxyNetworkSettings(tunnelRemoteAddress: "127.0.0.1")
        // Before the blocker starts, or it would fetch lists that the user has switched off.
        if let lists = options?[Order.listsAtStart] as? Data {
            try? JSONDecoder().decode(ListChoices.self, from: lists).keep()
        }
        do {
            try startBlocker()
            settings.includedNetworkRules = ["0.0.0.0", "::"].map {
                let anywhere = Network.NWEndpoint.hostPort(host: .init($0), port: 443)
                return NENetworkRule(destinationNetworkEndpoint: anywhere, prefix: 0, protocol: .any)
            }
            Reception.shared.isBlocking = true
            log.notice("started")
        } catch {
            log.error("running without the blocker: \(String(describing: error), privacy: .public)")
        }
        try await setTunnelNetworkSettings(settings)
    }

    override func stopProxy(with reason: NEProviderStopReason) async { Reception.shared.isBlocking = false }

    private func startBlocker() throws {
        guard let dir = Shared.folder else { throw Failure.noFolder }
        freopen(dir.appending(path: "blocker.log").path, "w", stdout)
        setvbuf(stdout, nil, _IOLBF, 0)
        neverDecrypt = try resource("never-decrypt")
        let known = try Browser.all()
        let key = try RootKey.open(in: dir)
        guard
            key.withUnsafeBytes({
                ad150_start(dir.path, $0.bindMemory(to: UInt8.self).baseAddress, RootKey.sign)
            }) == 0
        else { throw Failure.blocker }
        if FileManager.default.fileExists(atPath: dir.appending(path: "log-requests").path) {
            testBrowser = try Browsers([
                .init(name: "test", team: String(Shared.group.prefix(10)), identifiers: ["browser"])
            ])
        }
        browsers = try Browsers(known)
    }

    private func resource<T: Decodable>(_ name: String) throws -> T {
        try JSONDecoder().decode(
            T.self, from: Data(contentsOf: Bundle.main.url(forResource: name, withExtension: "json")!))
    }

    /// What macOS says about a connection. Only for tests: it names sites.
    private func describe(_ flow: NEAppProxyFlow, _ remote: Any) {
        guard verbose else { return }
        let process = flow.metaData.sourceAppAuditToken.map(processOf) ?? -1
        print(
            #"{"event":"offered","app":"\#(flow.metaData.sourceAppSigningIdentifier)","pid":\#(process),"name":"\#(flow.remoteHostname ?? "")","to":"\#(remote)"}"#
        )
    }

    override func handleNewFlow(_ flow: NEAppProxyFlow) -> Bool {
        guard let flow = flow as? NEAppProxyTCPFlow, let token = flow.metaData.sourceAppAuditToken,
            case .hostPort(let host, port: 443) = flow.remoteFlowEndpoint
        else { return false }
        describe(flow, flow.remoteFlowEndpoint)
        // Chrome's extension, with news for ad150. It works in a browser that is switched off too.
        if "\(host)" == Self.extensionAddress,
            testBrowser?.name(token) != nil
                || browsers?.name(token) != nil && Served.shared.trusts(userOf(token))
        {
            guard let relay = Relay(Handed(flow)) else { return false }
            relay.start(host: Self.extensionAddress, port: "443", browser: browsers?.name(token))
            return true
        }
        guard let name = flow.remoteHostname?.lowercased(), decrypts(name), serves(token),
            let relay = Relay(Handed(flow))
        else { return false }
        relay.start(host: name, port: "443")
        return true
    }

    /// A browser's HTTP/3, which ad150 cannot read. Refused, it uses an ordinary connection.
    ///
    /// The replacement for this method drops what it declines, which would stop every other
    /// app's HTTP/3. This one lets it go direct. Marked deprecated itself, as it is, so that the
    /// compiler does not warn about the types it has to name.
    @available(macOS, deprecated: 15.0)
    override func handleNewUDPFlow(
        _ flow: NEAppProxyUDPFlow, initialRemoteEndpoint remote: NetworkExtension.NWEndpoint
    ) -> Bool {
        describe(flow, "udp \(remote)")
        guard (remote as? NWHostEndpoint)?.port == "443", let token = flow.metaData.sourceAppAuditToken,
            decrypts(flow.remoteHostname?.lowercased() ?? ""), serves(token)
        else { return false }
        refuse(flow)
        return true
    }

    /// Whether it is a browser of a user who wants it filtered.
    private func serves(_ token: Data) -> Bool {
        if testBrowser?.name(token) != nil { return true }
        guard let name = browsers?.name(token) else { return false }
        return Served.shared.wants(name, userOf(token))
    }

    private func decrypts(_ name: String) -> Bool {
        !neverDecrypt.contains { name == $0 || name.hasSuffix(".\($0)") }
    }

    private func refuse(_ flow: NEAppProxyFlow) {
        flow.closeReadWithError(Failure.refused)
        flow.closeWriteWithError(Failure.refused)
    }

    enum Failure: Error { case noFolder, blocker, refused }
}

private func processOf(_ token: Data) -> pid_t {
    token.withUnsafeBytes { audit_token_to_pid($0.loadUnaligned(as: audit_token_t.self)) }
}

private func userOf(_ token: Data) -> uid_t {
    token.withUnsafeBytes { audit_token_to_euid($0.loadUnaligned(as: audit_token_t.self)) }
}

/// A flow from macOS, as the relay sees it.
private final class Handed: Flow {
    private let flow: NEAppProxyTCPFlow
    init(_ flow: NEAppProxyTCPFlow) { self.flow = flow }
    func read(_ done: @escaping (Data?, Error?) -> Void) { flow.readData(completionHandler: done) }
    func write(_ data: Data, _ done: @escaping (Error?) -> Void) {
        flow.write(data, withCompletionHandler: done)
    }
    func open(_ done: @escaping (Error?) -> Void) {
        flow.open(withLocalFlowEndpoint: nil, completionHandler: done)
    }
    func finishWriting() { flow.closeWriteWithError(nil) }
    func close(_ error: Error?) {
        flow.closeReadWithError(error)
        flow.closeWriteWithError(error)
    }
}
