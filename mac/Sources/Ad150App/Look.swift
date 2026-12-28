import Ad150Kit
import Charts
import SwiftUI

extension Blocker {
    /// A sentence under the title.
    var detail: String {
        switch state {
        case .new: "Stopped before they reach your browser."
        case .asking(let what, _), .confirming(let what, _): what
        case .starting: "This takes a moment."
        case .blocking where isFresh: "Access \(edition.name) via the system bar icon."
        case .blocking:
            covered.isEmpty
                ? "No browsers are switched on. Choose some in Settings."
                : "Filtering \(covered.formatted())."
        case .paused: edition.whilePaused
        case .removing: "macOS may ask for your password."
        case .failed(let why): why
        }
    }

    var title: String {
        switch state {
        case .new: "Block ads and trackers"
        case .asking: "\(edition.approver) needs your approval"
        case .confirming: "One more step"
        case .starting: "Starting…"
        case .blocking: "Blocking ads"
        case .paused: "Paused"
        case .removing: "Removing…"
        case .failed: "Not blocking"
        }
    }
}

extension Blocker.State {
    var symbol: String {
        switch self {
        case .new, .asking, .confirming, .starting: "xmark.rectangle"
        case .blocking: "xmark.rectangle.fill"
        case .paused, .removing: "rectangle.slash"
        case .failed: "exclamationmark.triangle"
        }
    }

    var color: Color {
        switch self {
        case .new, .blocking: .brand
        case .asking, .confirming, .starting: .calm
        case .paused, .removing: .rest
        case .failed: .trouble
        }
    }
}

/// The button to press. The system's own turns grey whenever its window is not in front.
extension Button {
    /// Pictures of the app cannot show glass.
    @ViewBuilder func glass() -> some View {
        #if DEBUG
            if Pictures.folder != nil { buttonStyle(.bordered) } else { buttonStyle(.glass) }
        #else
            buttonStyle(.glass)
        #endif
    }
}

extension View {
    /// Pictures of the app show macOS's own switches without their colour, as if off.
    @ViewBuilder func switches() -> some View {
        #if DEBUG
            if Pictures.folder != nil { toggleStyle(DrawnSwitch()) } else { toggleStyle(.switch) }
        #else
            toggleStyle(.switch)
        #endif
    }
}

#if DEBUG
    private struct DrawnSwitch: ToggleStyle {
        @Environment(\.controlSize) private var size

        func makeBody(configuration: Configuration) -> some View {
            let height: CGFloat = size == .large ? 24 : 16
            LabeledContent {
                Capsule().fill(configuration.isOn ? AnyShapeStyle(.tint) : AnyShapeStyle(.quaternary))
                    .overlay(alignment: configuration.isOn ? .trailing : .leading) {
                        Capsule().fill(.white).frame(width: height * 1.35).padding(height / 12)
                    }
                    .frame(width: height * 2.25, height: height)
            } label: {
                configuration.label
            }
        }
    }
#endif

struct Primary: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.fontWeight(.semibold).foregroundStyle(Color(light: 0xFFFFFF, dark: 0x10201A))
            .padding(.horizontal, 24).padding(.vertical, 8)
            .background(Color.brand, in: .capsule)
            .brightness(configuration.isPressed ? -0.1 : 0)
    }
}

extension Color {
    /// The green of the extension's switch.
    static let brand = Color(light: 0x1F7A4D, dark: 0x4FBF86)
    static let calm = Color(light: 0x3D6A8A, dark: 0x86B4D4)
    static let rest = Color(light: 0x6B6F76, dark: 0xA5ADB8)
    static let trouble = Color(light: 0xB3462B, dark: 0xF08A6C)

    init(light: Int, dark: Int) {
        self.init(
            nsColor: NSColor(name: nil) { appearance in
                let value = appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? dark : light
                let part = { (shift: Int) in CGFloat(value >> shift & 0xFF) / 255 }
                return NSColor(srgbRed: part(16), green: part(8), blue: part(0), alpha: 1)
            })
    }
}

/// The mark in its rings: the state at a glance.
struct Emblem: View {
    var state: Blocker.State
    var size: CGFloat = 112
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        ZStack {
            Circle().fill(state.color.opacity(0.08))
            Circle().fill(state.color.opacity(0.12)).padding(size * 0.11)
            Circle().fill(state.color.gradient).padding(size * 0.22)
                .shadow(color: state.color.opacity(0.35), radius: size * 0.08, y: size * 0.03)
            Image(systemName: state.symbol)
                .font(.system(size: size * 0.27, weight: .semibold))
                .foregroundStyle(Color(light: 0xFFFFFF, dark: 0x10201A))
                .contentTransition(reduceMotion ? .identity : .symbolEffect(.replace))
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

/// Today's number large, and the week beside or below it.
struct WeekChart: View {
    var days: [History.Day]
    var showsDays = true

    var body: some View {
        // Never less than ten, or a single blocked request would look like a busy day.
        let top = max(10, days.map(\.count).max() ?? 0)
        Chart(days) { day in
            BarMark(
                x: .value("Day", day.date, unit: .day),
                y: .value("Blocked", max(Double(day.count), Double(top) * 0.03)),
                width: .ratio(0.62)
            )
            .clipShape(.rect(cornerRadius: 4))
            .foregroundStyle(day.id == days.last?.id ? Color.brand : Color.brand.opacity(0.3))
            .accessibilityLabel(day.date.formatted(.dateTime.weekday(.wide)))
            .accessibilityValue("\(day.count) blocked")
        }
        .chartYScale(domain: 0...top)
        .chartYAxis(.hidden)
        .chartXAxis {
            if showsDays {
                AxisMarks(values: .stride(by: .day)) { _ in
                    AxisValueLabel(format: .dateTime.weekday(.abbreviated), centered: true)
                }
            }
        }
    }
}

public struct Card<Content: View>: View {
    var content: Content

    public init(@ViewBuilder content: () -> Content) { self.content = content() }

    public var body: some View {
        content
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color(light: 0xFFFFFF, dark: 0x2A2D31), in: .rect(cornerRadius: 16))
            .overlay {
                RoundedRectangle(cornerRadius: 16).strokeBorder(.separator.opacity(0.6), lineWidth: 0.5)
            }
    }
}

/// Runs again when the date changes, so that "today" is always today.
struct EachDay<Content: View>: View {
    @ViewBuilder var content: () -> Content
    @State private var changes = 0

    var body: some View {
        content()
            .id(changes)
            .onReceive(
                NotificationCenter.default.publisher(for: .NSCalendarDayChanged).receive(on: RunLoop.main)
            ) { _ in
                changes += 1
            }
    }
}
