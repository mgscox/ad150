import SwiftUI

/// What the status bar item opens. A panel rather than a menu, for the switch and the live count.
struct StatusPanel: View {
    var blocker: Blocker
    var openWindow: () -> Void
    var openSettings: () -> Void

    /// The first time, the window says what macOS is about to ask.
    private func toggle() {
        if blocker.state == .new { openWindow() }
        blocker.toggle()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(spacing: 12) {
                Emblem(state: blocker.state, size: 48)
                VStack(alignment: .leading, spacing: 0) {
                    Text(blocker.title).font(.headline)
                    Text(blocker.detail).font(.callout).foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .accessibilityElement(children: .combine)
                Spacer(minLength: 0)
                Toggle("Block ads", isOn: Binding(get: { blocker.isOn }, set: { _ in toggle() }))
                    .toggleStyle(.switch).labelsHidden().tint(.brand)
                    .help(blocker.isOn ? "Pause blocking" : "Resume blocking")
            }
            EachDay {
                let days = blocker.history.days(7)
                HStack(alignment: .bottom) {
                    VStack(alignment: .leading, spacing: 0) {
                        Text(days.last?.count ?? 0, format: .number)
                            .font(.system(size: 28, weight: .semibold, design: .rounded)).monospacedDigit()
                        Text("blocked today").font(.callout)
                            .foregroundStyle(.secondary)
                        if blocker.countsBanners {
                            Text("\(blocker.banners.days(1).last?.count ?? 0) cookie banners")
                                .font(.callout).foregroundStyle(.secondary).monospacedDigit()
                        }
                    }
                    Spacer()
                    WeekChart(days: days, showsDays: false).frame(width: 128, height: 44)
                }
            }
            Divider()
            HStack(spacing: 8) {
                Button("Open \(blocker.edition.name)", action: openWindow)
                Spacer()
                Button("Settings", systemImage: "gearshape", action: openSettings).help("Settings")
                    .labelStyle(.iconOnly)
                Button("Quit \(blocker.edition.name)", systemImage: "power") { NSApp.terminate(nil) }.help(
                    "Quit \(blocker.edition.name)"
                )
                .labelStyle(.iconOnly)
            }
        }
        .padding(16)
        .frame(width: 320)
        // Solid, arrow included: the usual glass is hard to read over a dark desktop.
        .background { Color(light: 0xF4F6F5, dark: 0x1D2024).ignoresSafeArea() }
    }
}
