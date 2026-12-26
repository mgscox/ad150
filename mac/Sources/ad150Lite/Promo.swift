import Ad150App
import SwiftUI

/// Tells of the full version, which is a separate app from the website.
struct Promo: View {
    static func view(at place: Edition.Place) -> AnyView { AnyView(Promo(place: place)) }

    var place: Edition.Place
    @AppStorage("hidesPromo") private var isHidden = false

    private let title = "The full ad150"
    private let detail = "A separate app that also blocks in Chrome and Edge, and more in Safari."

    var body: some View {
        switch place {
        case .window: if !isHidden { card }
        case .settings:
            LabeledContent {
                link
            } label: {
                Text(title)
                Text(detail)
            }
        }
    }

    private var card: some View {
        Card {
            VStack(alignment: .leading, spacing: 12) {
                HStack(alignment: .top, spacing: 12) {
                    VStack(alignment: .leading, spacing: 0) {
                        Text(title).fontWeight(.medium)
                        Text(detail).font(.callout).foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .accessibilityElement(children: .combine)
                    Spacer(minLength: 8)
                    Button {
                        isHidden = true
                    } label: {
                        Image(systemName: "xmark").foregroundStyle(.secondary)
                            .frame(width: 24, height: 24).contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Hide “\(title)”")
                    .help("Hide this for good")
                }
                link
            }
        }
    }

    private var link: some View {
        Link("See ad150 for Mac", destination: URL(string: "https://ad150.app")!)
            .buttonStyle(.bordered)
    }
}
