import Ad150Kit
import ServiceManagement
import SwiftUI

struct SettingsView: View {
    static let showsStatusItem = "showsStatusItem"

    var blocker: Blocker
    @AppStorage(showsStatusItem) private var showsStatusItem = true
    @State private var opensAtLogin = SMAppService.mainApp.status == .enabled
    @State private var loginProblem: String?

    var body: some View {
        Form {
            Section {
                Toggle("Open at login", isOn: Binding(get: { opensAtLogin }, set: setOpensAtLogin))
                if let loginProblem { Text(loginProblem).font(.callout).foregroundStyle(Color.trouble) }
                Toggle(isOn: $showsStatusItem) {
                    Text("Show in the status bar")
                    Text("When you close the window, ad150 stays in the status bar and leaves the Dock.")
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
        }
        .formStyle(.grouped)
        .tint(.brand)
        .frame(width: 440)
        .fixedSize(horizontal: false, vertical: true)
    }

    private func setOpensAtLogin(_ on: Bool) {
        loginProblem = nil
        do {
            if on { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
        } catch { loginProblem = error.localizedDescription }
        let status = SMAppService.mainApp.status
        if status == .requiresApproval {
            loginProblem = "Allow ad150 in System Settings › General › Login Items."
        }
        opensAtLogin = status == .enabled
    }
}
