import SwiftUI

struct SettingsView: View {
  let setup: Setup
  @State private var confirming = false
  @State private var lists: [(name: String, updated: Date)] = []

  var body: some View {
    Form {
      Section {
        Toggle(isOn: Binding(get: { setup.opensAtLogin }, set: setup.openAtLogin)) {
          Text("Open at login")
          Text("Without this, blocking stops when the Mac restarts, until you open ad150.")
        }
        if let loginProblem = setup.loginProblem { Label(loginProblem, systemImage: "exclamationmark.triangle").font(.callout) }
      }
      Section("Browsers") {
        ForEach(setup.installed, id: \.self) { name in
          Toggle(name, isOn: Binding(get: { !setup.switchedOff.contains(name) }, set: { setup.cover(name, $0) }))
        }
      }
      Section("Filter lists") {
        if lists.isEmpty { Text("They arrive when ad150 is first turned on.").foregroundStyle(.secondary) }
        ForEach(lists, id: \.name) { list in
          LabeledContent(list.name) { Text(list.updated, format: .relative(presentation: .named)) }
        }
      }
      Section {
        LabeledContent {
          Button("Remove…", role: .destructive) { confirming = true }
        } label: {
          Text("Remove ad150 from this Mac")
          Text("Takes away its filter and its certificate, then you can delete the app.")
        }
        if let problem = setup.problem { Label(problem, systemImage: "exclamationmark.triangle").font(.callout) }
      }
    }
    .formStyle(.grouped).frame(width: 440).fixedSize(horizontal: false, vertical: true)
    .onAppear(perform: readLists)
    .confirmationDialog("Remove ad150 from this Mac?", isPresented: $confirming) {
      Button("Remove", role: .destructive) { Task { await setup.removeAll() } }
    } message: {
      Text("Ads will come back. macOS may ask for your password.")
    }
  }

  private static let names = [
    "easylist": "EasyList", "easyprivacy": "EasyPrivacy", "peter-lowe": "Peter Lowe’s list", "ublock-badware": "uBlock badware",
    "ublock-filters": "uBlock filters", "ublock-privacy": "uBlock privacy", "ublock-quick-fixes": "uBlock quick fixes",
    "ublock-unbreak": "uBlock unbreak", "urlhaus": "URLhaus",
  ]

  private func readLists() {
    guard let folder = Shared.folder?.appending(path: "lists") else { return }
    let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: [.contentModificationDateKey])) ?? []
    lists = files.compactMap { file in
      guard let name = Self.names[file.deletingPathExtension().lastPathComponent],
        let updated = try? file.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate
      else { return nil }
      return (name, updated)
    }.sorted { $0.name < $1.name }
  }
}
