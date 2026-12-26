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
/// to be switched on. Others need it added by hand until it is in the Chrome Web Store.
struct InstallExtension: View {
    var browser: String
    @State private var isExplaining = false

    var body: some View {
        Button("Install Extension…") {
            if browser == "Safari" { Tidying.showSetting() } else { isExplaining = true }
        }
        .help(
            browser == "Safari"
                ? "Opens Safari’s settings. Tick ad150, then choose Always Allow on Every Website."
                : "Shows how to add it to \(browser)"
        )
        .popover(isPresented: $isExplaining, arrowEdge: .bottom) { InstallSteps(browser: browser) }
    }
}

struct InstallSteps: View {
    var browser: String
    /// Where the switch is on that page.
    private var developerMode: String { browser == "Microsoft Edge" ? "on the left" : "top right" }
    private var address: String { browser == "Microsoft Edge" ? "edge://extensions" : "chrome://extensions" }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Add ad150 to \(browser)").font(.headline)
            step(1, "Open \(address)") {
                Button("Copy") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(address, forType: .string)
                }
                .help("Copy the address, to paste in \(browser)")
            }
            step(2, "Turn on Developer mode, \(developerMode)") {}
            step(3, "Drag folder onto page") {
                Button("Show Folder") {
                    guard let folder = Bundle.main.resourceURL?.appending(path: "ad150 for Chrome") else {
                        return
                    }
                    NSWorkspace.shared.activateFileViewerSelecting([folder])
                }
            }
            Text("Keep ad150 in Applications: \(browser) uses the folder inside it.")
                .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
        .padding(16)
        .frame(width: 340)
    }

    private func step(_ number: Int, _ text: String, @ViewBuilder _ button: () -> some View) -> some View {
        HStack(spacing: 8) {
            Text("\(number).").foregroundStyle(.secondary).monospacedDigit()
            Text(text)
            Spacer(minLength: 8)
            button()
        }
        .frame(minHeight: 24)
    }
}
