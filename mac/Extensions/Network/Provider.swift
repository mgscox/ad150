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
    private let trust = OSAllocatedUnfairLock(
        initialState: (given: false, checked: ContinuousClock.now - .seconds(60)))

    /// Never fails, so that a broken blocker is not started over and over. If it cannot start,
    /// this runs without it and declines every connection, which then go direct.
    override func startProxy(options: [String: Any]?) async throws {
        let settings = NETransparentProxyNetworkSettings(tunnelRemoteAddress: "127.0.0.1")
        do {
            try startBlocker()
            settings.includedNetworkRules = ["0.0.0.0", "::"].map {
                let anywhere = Network.NWEndpoint.hostPort(host: .init($0), port: 443)
                return NENetworkRule(destinationNetworkEndpoint: anywhere, prefix: 0, protocol: .any)
            }
            log.notice("started")
        } catch {
            log.error("running without the blocker: \(String(describing: error), privacy: .public)")
        }
        try await setTunnelNetworkSettings(settings)
    }

    override func handleAppMessage(_ message: Data) async -> Data? {
        guard let browsers else { return Data() }
        switch Order(rawValue: String(decoding: message, as: UTF8.self)) {
        case .report:
            browsers.switchOff(SwitchedOff.read())
            var room = [UInt8](repeating: 0, count: 65536)
            let length = ad150_report(&room, room.count)
            return Data(room.prefix(length))
        case .updateLists: ad150_update_lists()
        case .readLists: ad150_read_lists()
        case nil: break
        }
        return nil
    }

    private func startBlocker() throws {
        guard let dir = Shared.folder else { throw Failure.noFolder }
        freopen(dir.appending(path: "blocker.log").path, "w", stdout)
        setvbuf(stdout, nil, _IOLBF, 0)
        neverDecrypt = try resource("never-decrypt")
        let known = try Browser.all()
        let key = try RootKey.open()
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
        let browsers = try Browsers(known)
        browsers.switchOff(SwitchedOff.read())
        self.browsers = browsers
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
            testBrowser?.know(token) == true || browsers?.know(token) == true && trusted
        {
            guard let relay = Relay(Handed(flow)) else { return false }
            relay.start(host: Self.extensionAddress, port: "443")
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
    /// app's HTTP/3. This one lets it go direct.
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

    /// Until the certificate is trusted, taking a browser's connections would only break them.
    private func serves(_ token: Data) -> Bool {
        testBrowser?.include(token) == true || browsers?.include(token) == true && trusted
    }

    /// Asked again after a second, so that ad150 starts, and stops, as the user decides.
    private var trusted: Bool {
        trust.withLock { trust in
            if .now - trust.checked > .seconds(1) { trust = (Trust.given, .now) }
            return trust.given
        }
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
