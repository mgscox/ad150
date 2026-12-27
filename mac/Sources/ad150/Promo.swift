import Ad150App
import SwiftUI

/// A way to support ad150. Only this version has it: the App Store has its own rules on donations.
struct Promo: View {
    /// A page of ad150's own, which sends the browser on.
    private static let page = URL(string: "https://ad150.app/coffee")!

    var place: Edition.Place
    @AppStorage("hidesCoffee") private var isHidden = false

    static func view(in place: Edition.Place) -> AnyView { AnyView(Promo(place: place)) }

    var body: some View {
        switch place {
        case .window: if !isHidden { card }
        case .settings: LabeledContent("Support ad150") { link }
        }
    }

    private var card: some View {
        Card {
            HStack(spacing: 12) {
                Text("Support ad150").fontWeight(.medium).fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 8)
                link
                Button("Hide", systemImage: "xmark") { isHidden = true }
                    .labelStyle(.iconOnly).buttonStyle(.borderless)
                    .help("Hide this for good")
                    .accessibilityLabel("Hide “Support ad150”")
            }
        }
    }

    private var link: some View {
        Link(destination: Self.page) { Label("Buy Me a Coffee", systemImage: "cup.and.saucer") }
            .buttonStyle(.bordered)
            .help("Opens ad150.app in your browser")
    }
}
