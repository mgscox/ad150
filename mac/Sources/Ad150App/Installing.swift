import Ad150Kit
import SwiftUI

/// Whether ad150's extension is on in one browser, and a way to put that right.
struct TidierState: View {
    var tidier: Tidier
    var showsSafari = false

    var body: some View {
        HStack(spacing: 8) {
            switch tidier.state {
            case .on:
                if showsSafari, tidier.browser == "Safari" {
                    Button("Show in Safari…") { Tidying.showSetting() }
                }
            case .off: InstallExtension(browser: tidier.browser)
            case .unsupported: Text("Not supported yet").font(.callout).foregroundStyle(.secondary)
            }
            Image(systemName: symbol).foregroundStyle(color).help(words).accessibilityLabel(words)
        }
    }

    // A shape as well as a color, for people who cannot tell red from green.
    private var symbol: String {
        switch tidier.state {
        case .on: "checkmark.circle.fill"
        case .off: "xmark.circle.fill"
        case .unsupported: "minus.circle"
        }
    }

    private var color: Color {
        switch tidier.state {
        case .on: .brand
        case .off: .trouble
        case .unsupported: .rest
        }
    }

    private var words: String {
        switch tidier.state {
        case .on: "On"
        case .off: "Off"
        case .unsupported: "Not supported yet"
        }
    }
}

/// No browser lets an app add an extension by itself. Safari's comes with the app and only has
/// to be switched on. Others add it from the Chrome Web Store, once the user agrees there.
struct InstallExtension: View {
    var browser: String

    var body: some View {
        Button("Install Extension…") {
            if browser == "Safari" { Tidying.showSetting() } else { Tidying.openStore(in: browser) }
        }
        .help(
            browser == "Safari"
                ? "Opens Safari’s settings. Tick ad150, then choose Always Allow on Every Website."
                : "Opens the Chrome Web Store in \(browser)"
        )
    }
}
