import Ad150Kit
import SwiftUI

/// What does the blocking. Each version of ad150 has its own, and the rest of the app is the same.
public protocol Engine: AnyObject {
    var edition: Edition { get }
    /// Called when the blocker begins to work for this user, with the totals it starts from.
    var hasStarted: (_ blocked: Int, _ banners: Int) -> Void { get set }

    /// Gets ready. Whether to turn it on, because the user has agreed to it before.
    func open() async -> Bool
    /// Asks the user for whatever it needs, saying so through `asking`, with the page of System
    /// Settings to open for it, if any. Before a prompt that is easy to miss, `confirming` shows why
    /// and a button, and waits for the click. Whether that was the first time.
    func turnOn(asking: (String, URL?) -> Void, confirming: (String, String) async -> Void) async throws
        -> Bool
    func turnOff() async throws
    /// Takes back everything the user agreed to.
    func remove() async throws
    /// How it is doing, asked once a second. Nil if that cannot be told now. Does nothing while
    /// `isBusy`, when it is being turned on or off.
    func look(isBusy: () -> Bool) async -> Health?
    func updateLists() async
    /// The user has chosen other lists. One that is not running reads the choice when it starts.
    func readLists() async
    func explain(_ error: any Error) -> String
}

public enum Health {
    /// Not agreed to, or no longer.
    case new
    case paused, starting
    case running([Report])
    case failed(String)
}

/// How the versions differ in what they say and show.
public struct Edition: Sendable {
    public struct Promise: Sendable {
        var text: String
        var symbol: String
        public init(_ text: String, _ symbol: String) { (self.text, self.symbol) = (text, symbol) }
    }

    /// Where a promo shows.
    public enum Place: Sendable {
        /// Below everything else, once ad150 is set up.
        case window
        /// At the end of the General tab.
        case settings
    }

    var name: String
    /// Before it is first turned on.
    var promises: [Promise]
    /// Who asks the user to agree when it is first turned on.
    var approver: String
    var whilePaused: String
    /// Beside the switch for opening at login.
    var withoutLogin: String
    var choosesBrowsers: Bool
    /// Whether there is anything to take back before the app is deleted.
    var isRemovable: Bool
    var stopsOnQuit: Bool
    /// Whether to ask before opening at login, as the App Store wants. Otherwise turning it on is enough.
    var asksBeforeLogin: Bool
    /// Whether it puts scripts into pages, which the user can then switch off.
    var runsPageScripts: Bool
    /// Something the version would like the user to know of.
    var promo: (@MainActor @Sendable (Place) -> AnyView)?

    public init(
        name: String, promises: [Promise], approver: String, whilePaused: String, withoutLogin: String,
        choosesBrowsers: Bool, isRemovable: Bool, stopsOnQuit: Bool, asksBeforeLogin: Bool = false,
        runsPageScripts: Bool = false, promo: (@MainActor @Sendable (Place) -> AnyView)? = nil
    ) {
        self.runsPageScripts = runsPageScripts
        (self.promo, self.asksBeforeLogin) = (promo, asksBeforeLogin)
        (self.name, self.promises) = (name, promises)
        (self.approver, self.whilePaused) = (approver, whilePaused)
        self.withoutLogin = withoutLogin
        (self.choosesBrowsers, self.isRemovable, self.stopsOnQuit) = (
            choosesBrowsers, isRemovable, stopsOnQuit
        )
    }
}
