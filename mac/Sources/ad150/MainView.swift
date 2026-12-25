import Ad150Kit
import SwiftUI

struct MainView: View {
    var blocker: Blocker
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        VStack(spacing: 0) {
            hero
            VStack(spacing: 12) {
                EachDay { numbers }
                connections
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
    }

    private var hero: some View {
        VStack(spacing: 16) {
            Emblem(state: blocker.state)
            VStack(spacing: 4) {
                Text(blocker.state.title).font(.title.weight(.semibold))
                Text(blocker.state.detail)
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
        case .paused:
            Button("Resume Blocking") { blocker.start() }
                .buttonStyle(.glassProminent).tint(.brand).controlSize(.large)
        case .failed:
            Button("Try Again") { blocker.start() }.buttonStyle(.glass).controlSize(.large)
        default:
            Button("Pause Blocking") { blocker.pause() }.buttonStyle(.glass).controlSize(.large)
        }
    }

    private var numbers: some View {
        let days = blocker.history.days(7)
        let today = days.last?.count ?? 0
        let week = days.reduce(0) { $0 + $1.count }
        return Card {
            VStack(alignment: .leading, spacing: 12) {
                HStack(alignment: .firstTextBaseline) {
                    VStack(alignment: .leading, spacing: 0) {
                        Text("Blocked today").foregroundStyle(.secondary)
                        Text(today, format: .number)
                            .font(.system(size: 40, weight: .semibold, design: .rounded))
                            .monospacedDigit()
                            .contentTransition(reduceMotion ? .identity : .numericText(value: Double(today)))
                            .animation(reduceMotion ? nil : .snappy, value: today)
                    }
                    Spacer()
                    Text("\(week, format: .number) in 7 days").foregroundStyle(.secondary).monospacedDigit()
                }
                WeekChart(days: days).frame(height: 96)
            }
        }
    }

    private var connections: some View {
        Card {
            VStack(spacing: 12) {
                Row(symbol: "globe", title: "Browser", detail: browser) {
                    if blocker.state == .blocking {
                        Image(systemName: "checkmark.circle.fill").foregroundStyle(Color.brand)
                            .accessibilityHidden(true)
                    }
                }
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

    private var browser: String {
        switch blocker.state {
        case .blocking: "Connected"
        case .paused: "Not filtered while paused"
        default: "Not connected"
        }
    }

    private var listSummary: String {
        if blocker.lists.isEmpty { return blocker.isOn ? "Loading…" : "Not loaded" }
        let arrived = blocker.lists.compactMap(\.updated)
        guard let newest = arrived.max() else { return "Fetching for the first time" }
        if !blocker.failedLists.isEmpty {
            return "\(blocker.failedLists.count) couldn’t be updated. The old copies stay in use."
        }
        if arrived.count < blocker.lists.count { return "\(arrived.count) of \(blocker.lists.count) ready" }
        return "\(arrived.count) lists, updated \(newest.ago)"
    }
}

extension Blocker {
    var canUpdateLists: Bool { (state == .blocking || state == .waiting) && !isUpdatingLists }
}

extension Date {
    var ago: String {
        timeIntervalSinceNow > -60 ? "just now" : formatted(.relative(presentation: .named))
    }
}

private struct Row<Accessory: View>: View {
    var symbol: String
    var title: String
    var detail: String
    @ViewBuilder var accessory: Accessory

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: symbol).font(.title3).foregroundStyle(.secondary).frame(width: 24)
                .accessibilityHidden(true)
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
