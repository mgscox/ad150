import Ad150Kit
import SwiftUI

struct SettingsView: View {
    static let showsStatusItem = "showsStatusItem"

    var blocker: Blocker
    @AppStorage(showsStatusItem) private var showsStatusItem = true
    @State private var isRemoving = false

    var body: some View {
        Form {
            Section {
                Toggle(isOn: Binding(get: { blocker.opensAtLogin }, set: blocker.openAtLogin)) {
                    Text("Open at login")
                    Text("Without this, blocking stops when the Mac restarts, until you open ad150.")
                }
                Toggle(isOn: $showsStatusItem) {
                    Text("Show in the system bar")
                    Text("When you close the window, ad150 stays in the system bar and leaves the Dock.")
                }
            }
            Section("Browsers") {
                ForEach(blocker.browsers + blocker.unsupported, id: \.self) { name in
                    if blocker.unsupported.contains(name) {
                        LabeledContent(name) {
                            TidierState(tidier: Tidier(browser: name, state: .unsupported))
                        }
                    } else {
                        Toggle(
                            name,
                            isOn: Binding(
                                get: { !blocker.switchedOff.contains(name) }, set: { blocker.cover(name, $0) }
                            ))
                    }
                }
            }
            Section {
                ForEach(blocker.tidiers) { tidier in
                    LabeledContent(tidier.browser) { TidierState(tidier: tidier, showsSafari: true) }
                }
            } header: {
                // Above the browsers, so that it stays with its title however many there are.
                VStack(alignment: .leading, spacing: 4) {
                    Text("Cookie banners")
                    Text(
                        "Refuses cookies where it can, and hides banners that only accept. Needs ad150’s extension in each browser."
                    )
                    .font(.callout).fontWeight(.regular).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                }
            }
            Section("Filter lists") {
                if blocker.lists.isEmpty {
                    Text("The lists show here while ad150 is running.").foregroundStyle(.secondary)
                }
                ForEach(blocker.lists) { list in
                    LabeledContent(list.title) {
                        if blocker.failedLists.contains(list.name) {
                            Label("Couldn’t update", systemImage: "exclamationmark.triangle")
                                .foregroundStyle(Color.trouble)
                        } else {
                            Text(list.updated?.ago ?? "Not here yet")
                        }
                    }
                }
            }
            Section {
                LabeledContent {
                    Button("Remove…", role: .destructive) { isRemoving = true }
                } label: {
                    Text("Remove ad150 from this Mac")
                    Text("Takes away its filter and its certificate. Then you can delete the app.")
                }
                if let problem = blocker.problem {
                    Label(problem, systemImage: "exclamationmark.triangle").font(.callout)
                        .foregroundStyle(Color.trouble)
                }
            }
        }
        .confirmationDialog("Remove ad150 from this Mac?", isPresented: $isRemoving) {
            Button("Remove", role: .destructive) { Task { await blocker.removeAll() } }
        } message: {
            Text("Ads will come back. macOS may ask for your password.")
        }
        .formStyle(.grouped)
        .task { await blocker.watchExtensions() }
        .tint(.brand)
        .frame(width: 440)
        .fixedSize(horizontal: false, vertical: true)
    }
}
