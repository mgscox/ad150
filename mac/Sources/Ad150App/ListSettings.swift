import Ad150Kit
import SwiftUI
import UniformTypeIdentifiers

/// The filter lists: a switch for each, and the user's own to add and remove.
struct ListSettings: View {
    var blocker: Blocker
    @State private var isTyping = false
    @State private var isChoosing = false
    @State private var address = ""
    @State private var removing: OwnList?

    var body: some View {
        Form {
            Section("Your lists") {
                ForEach(blocker.choices.own) { own in
                    HStack {
                        row(blocker.shownLists.first { $0.name == own.id }, own)
                        Button("Remove \(own.title)", systemImage: "minus.circle") { removing = own }
                            .labelStyle(.iconOnly).buttonStyle(.borderless).help("Remove this list")
                    }
                }
                Menu("Add List") {
                    Button("From a URL…") { isTyping = true }
                    Button("From a File…") { isChoosing = true }
                }
                .fixedSize()
                if let problem = blocker.listProblem {
                    Label(problem, systemImage: "exclamationmark.triangle").foregroundStyle(Color.trouble)
                }
            }
            Section("Included") {
                ForEach(blocker.shownLists.filter { FilterList.included.contains($0.name) }) { row($0, nil) }
            }
            if blocker.leftOut > 0 {
                Text(
                    "Safari has no room for \(blocker.leftOut) of the rules. Switch a list off to make some."
                )
                .foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
        .alert("Add a list from a URL", isPresented: $isTyping) {
            TextField("https://", text: $address)
            Button("Add") {
                blocker.addList(typed: address)
                address = ""
            }
            Button("Cancel", role: .cancel) { address = "" }
        } message: {
            Text("\(blocker.edition.name) keeps it up to date.")
        }
        .fileImporter(isPresented: $isChoosing, allowedContentTypes: [.plainText, .data]) { chosen in
            blocker.addList(chosen: chosen)
        }
        .confirmationDialog(
            "Remove \(removing?.title ?? "")?",
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            presenting: removing
        ) { list in
            Button("Remove", role: .destructive) { blocker.removeList(list) }
        }
    }

    @ViewBuilder private func row(_ list: FilterList?, _ own: OwnList?) -> some View {
        if let list {
            Toggle(
                isOn: Binding(
                    get: { !blocker.choices.off.contains(list.name) },
                    set: { blocker.use(list.name, $0) })
            ) {
                Text(own?.title ?? list.title)
                status(of: list, own)
            }
        }
    }

    @ViewBuilder private func status(of list: FilterList, _ own: OwnList?) -> some View {
        if blocker.choices.off.contains(list.name) {
            Text("Off")
        } else if blocker.failedLists.contains(list.name) {
            Label(
                own?.address == nil && own != nil ? "Couldn’t read the file" : "Couldn’t update",
                systemImage: "exclamationmark.triangle"
            )
            .foregroundStyle(Color.trouble)
        } else if let updated = list.updated {
            Text("Updated \(updated.ago)")
        } else if !blocker.lists.isEmpty {
            Text("Not here yet")
        }
    }
}
