import Ad150Kit
import SwiftUI

struct MainView: View {
    var blocker: Blocker
    var close: () -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        VStack(spacing: 0) {
            hero
            VStack(spacing: 12) {
                if isSettingUp {
                    promises
                } else {
                    if blocker.isFresh, blocker.edition.asksBeforeLogin { login }
                    EachDay { numbers }
                    connections
                    if let promo = blocker.edition.promo, !blocker.isFresh { promo(.window) }
                }
            }
            .padding([.horizontal, .bottom], 20)
        }
        .frame(width: 400)
        .background {
            ZStack(alignment: .top) {
                Color(light: 0xF4F6F5, dark: 0x1D2024)
                LinearGradient(
                    colors: [blocker.state.color.opacity(0.22), blocker.state.color.opacity(0)],
                    startPoint: .top, endPoint: .bottom
                )
                .frame(height: 320)
            }
            .ignoresSafeArea()
        }
        .animation(reduceMotion ? nil : .smooth(duration: 0.35), value: blocker.state)
        .task { await blocker.watchExtensions() }
    }

    private var hero: some View {
        VStack(spacing: 16) {
            Emblem(state: blocker.state)
            VStack(spacing: 4) {
                Text(blocker.title).font(.title.weight(.semibold))
                Text(blocker.detail)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    // Room for two lines, so that the window keeps its size.
                    .frame(maxWidth: 300, minHeight: 32, alignment: .top)
            }
            .accessibilityElement(children: .combine)
            action
        }
        .padding(.top, 8)
        .padding(.bottom, 24)
    }

    @ViewBuilder private var action: some View {
        switch blocker.state {
        case .new: Button("Turn On") { blocker.start() }.buttonStyle(Primary())
        case .paused: Button("Resume Blocking") { blocker.start() }.buttonStyle(Primary())
        case .failed: Button("Try Again") { blocker.start() }.buttonStyle(Primary())
        case .confirming(_, let button): Button(button) { blocker.start() }.buttonStyle(Primary())
        case .asking(_, let page?):
            Button("Open System Settings") { NSWorkspace.shared.open(page) }.buttonStyle(Primary())
        case .asking, .starting, .removing: ProgressView().controlSize(.small).frame(height: 32)
        case .blocking where blocker.isFresh:
            HStack(spacing: 20) {
                Button("Pause Blocking") { blocker.pause() }.buttonStyle(.borderless)
                Button("Done") {
                    blocker.isFresh = false
                    close()
                }
                .buttonStyle(Primary())
            }
        case .blocking:
            Button("Pause Blocking") { blocker.pause() }.glass().controlSize(.large)
        }
    }

    private var isSettingUp: Bool {
        switch blocker.state {
        case .new, .asking, .confirming: true
        default: false
        }
    }

    private var login: some View {
        Card {
            VStack(alignment: .leading, spacing: 8) {
                LoginSwitch(blocker: blocker).switches().fixedSize(horizontal: false, vertical: true)
                if let problem = blocker.problem {
                    Text(problem).font(.callout).foregroundStyle(.secondary)
                }
            }
        }
    }

    private var promises: some View {
        Card {
            VStack(alignment: .leading, spacing: 12) {
                ForEach(blocker.edition.promises, id: \.text) { promise($0.text, $0.symbol) }
            }
        }
    }

    private func promise(_ text: String, _ symbol: String) -> some View {
        HStack(spacing: 12) {
            Image(systemName: symbol).foregroundStyle(Color.brand).frame(width: 24).accessibilityHidden(true)
            Text(text)
        }
    }

    private var numbers: some View {
        let banners = blocker.banners.days(7)
        let days = blocker.history.days(7)
        return Card {
            VStack(alignment: .leading, spacing: 12) {
                HStack(alignment: .top, spacing: 16) {
                    total("Blocked today", days)
                    if blocker.countsBanners { total("Cookie banners today", banners) }
                }
                WeekChart(days: days).frame(height: 96)
            }
        }
    }

    private func total(_ title: String, _ days: [History.Day]) -> some View {
        let today = days.last?.count ?? 0
        let week = days.reduce(0) { $0 + $1.count }
        return VStack(alignment: .leading, spacing: 0) {
            Text(title).foregroundStyle(.secondary)
            Text(today, format: .number)
                .font(.system(size: 40, weight: .semibold, design: .rounded))
                .monospacedDigit()
                .contentTransition(reduceMotion ? .identity : .numericText(value: Double(today)))
                .animation(reduceMotion ? nil : .snappy, value: today)
            Text("\(week, format: .number) in 7 days").font(.callout).foregroundStyle(.secondary)
                .monospacedDigit()
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }

    private var connections: some View {
        Card {
            VStack(spacing: 12) {
                Row(symbol: "globe", title: "Browsers", detail: browsers) {
                    if blocker.state == .blocking {
                        Image(systemName: "checkmark.circle.fill").foregroundStyle(Color.brand)
                            .accessibilityHidden(true)
                    }
                }
                Divider().padding(.leading, 36)
                cookieBanners
                Divider().padding(.leading, 36)
                TimelineView(.everyMinute) { _ in
                    Row(symbol: "list.bullet.rectangle", title: "Filter lists", detail: listSummary) {
                        if blocker.isUpdatingLists {
                            ProgressView().controlSize(.small).accessibilityLabel("Updating filter lists")
                        } else {
                            Button("Update") { blocker.updateLists() }
                                .disabled(!blocker.canUpdateLists)
                                .help("Fetch the newest filter lists now")
                        }
                    }
                }
            }
        }
    }

    private var cookieBanners: some View {
        HStack(alignment: .top, spacing: 12) {
            RowSymbol(name: "hand.raised")
            VStack(alignment: .leading, spacing: 4) {
                Text("Cookie banners").fontWeight(.medium)
                ForEach(blocker.tidiers) { tidier in
                    HStack(spacing: 8) {
                        Text(tidier.browser).font(.callout).foregroundStyle(.secondary)
                        Spacer(minLength: 8)
                        TidierState(tidier: tidier)
                    }
                    .frame(minHeight: 24)
                }
            }
        }
    }

    private var browsers: String {
        if blocker.covered.isEmpty { return "None switched on" }
        let names = blocker.covered.formatted()
        return blocker.state == .blocking ? names : "\(names), not filtered now"
    }

    private var listSummary: String {
        if blocker.lists.isEmpty { return blocker.isOn ? "Loading…" : "Not loaded" }
        let wanted = blocker.shownLists.filter { !blocker.choices.off.contains($0.name) }
        if wanted.isEmpty { return "All switched off" }
        let arrived = wanted.compactMap(\.updated)
        guard let newest = arrived.max() else { return "Fetching for the first time" }
        if !blocker.failedLists.isEmpty {
            return "\(blocker.failedLists.count) couldn’t be updated. The old copies stay in use."
        }
        if arrived.count < wanted.count { return "\(arrived.count) of \(wanted.count) ready" }
        return "\(arrived.count) \(arrived.count == 1 ? "list" : "lists"), updated \(newest.ago)"
    }
}

extension Blocker {
    var canUpdateLists: Bool { state == .blocking && !isUpdatingLists }

    /// Once there is something to count, or something counting.
    var countsBanners: Bool {
        tidiers.contains { $0.state == .on }
            || banners.days(7).contains { $0.count > 0 }
    }
}

extension Date {
    var ago: String {
        timeIntervalSinceNow > -60 ? "just now" : formatted(.relative(presentation: .named))
    }
}

private struct RowSymbol: View {
    var name: String
    var body: some View {
        Image(systemName: name).font(.title3).foregroundStyle(.secondary).frame(width: 24)
            .accessibilityHidden(true)
    }
}

private struct Row<Accessory: View>: View {
    var symbol: String
    var title: String
    var detail: String
    @ViewBuilder var accessory: Accessory

    var body: some View {
        HStack(spacing: 12) {
            RowSymbol(name: symbol)
            VStack(alignment: .leading, spacing: 0) {
                Text(title).fontWeight(.medium)
                Text(detail).font(.callout).foregroundStyle(.secondary)
            }
            .accessibilityElement(children: .combine)
            Spacer(minLength: 8)
            accessory
        }
        .frame(minHeight: 32)
    }
}
