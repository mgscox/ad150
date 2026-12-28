import Ad150Kit
import SwiftUI

/// The scripts that ad150 puts into pages: a switch for all, and the sites that go without.
struct PageSettings: View {
    var blocker: Blocker
    @State private var isTyping = false
    @State private var address = ""

    var body: some View {
        Form {
            Section {
                Toggle(
                    isOn: Binding(get: { blocker.pageScripts.on }, set: { blocker.putScripts($0) })
                ) {
                    Text("Run scripts in pages")
                    Text("Blocks ads that come from the site itself, such as YouTube’s.")
                }
            }
            Section {
                ForEach(blocker.pageScripts.off.sorted(), id: \.self) { site in
                    LabeledContent(site) {
                        Button("Remove \(site)", systemImage: "minus.circle") {
                            blocker.putScripts(true, on: site)
                        }
                        .labelStyle(.iconOnly).buttonStyle(.borderless).help("Remove this site")
                    }
                }
                Button("Add Site…") { isTyping = true }
                if let problem = blocker.siteProblem {
                    Label(problem, systemImage: "exclamationmark.triangle").foregroundStyle(Color.trouble)
                }
            } header: {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Sites without scripts")
                    Text("Add a site here if it doesn’t work, then reload its page. Other blocking stays on.")
                        .font(.callout).fontWeight(.regular).foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .disabled(!blocker.pageScripts.on)
        }
        .formStyle(.grouped)
        .alert("Add a site", isPresented: $isTyping) {
            TextField("example.com", text: $address)
            Button("Add") {
                blocker.addSite(typed: address)
                address = ""
            }
            Button("Cancel", role: .cancel) { address = "" }
        } message: {
            Text("ad150 won’t run scripts in its pages.")
        }
    }
}
