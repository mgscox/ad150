import Ad150Kit
import AppKit
import SwiftUI

/// The settings window's tabs, in its toolbar as in Apple's own apps. The window takes the size
/// of the one that shows.
final class SettingsTabs: NSTabViewController {
    init(_ blocker: Blocker) {
        super.init(nibName: nil, bundle: nil)
        tabStyle = .toolbar
        add(GeneralSettings(blocker: blocker), "General", "gearshape")
        add(ListSettings(blocker: blocker).frame(height: 560), "Filter Lists", "list.bullet.rectangle")
        if blocker.edition.runsPageScripts {
            add(PageSettings(blocker: blocker).frame(height: 400), "Page Scripts", "curlybraces")
        }
    }

    required init?(coder: NSCoder) { nil }

    private func add(_ view: some View, _ title: String, _ symbol: String) {
        let content = NSHostingController(rootView: view.switches().tint(.brand).frame(width: 440))
        content.sizingOptions = .preferredContentSize
        content.title = title
        let item = NSTabViewItem(viewController: content)
        item.label = title
        item.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
        addTabViewItem(item)
    }

    override func tabView(_ tabView: NSTabView, didSelect item: NSTabViewItem?) {
        super.tabView(tabView, didSelect: item)
        fit()
    }

    override func viewWillAppear() {
        super.viewWillAppear()
        fit()
    }

    /// A tab can also grow while it shows, such as when a browser is found.
    override func preferredContentSizeDidChange(for child: NSViewController) {
        super.preferredContentSizeDidChange(for: child)
        fit()
    }

    /// Keeps the title bar where it is.
    private func fit() {
        guard let window = view.window, tabViewItems.indices.contains(selectedTabViewItemIndex),
            let content = tabViewItems[selectedTabViewItemIndex].viewController
        else { return }
        let size = window.frameRect(forContentRect: CGRect(origin: .zero, size: content.view.fittingSize))
            .size
        guard size != window.frame.size else { return }
        let origin = CGPoint(x: window.frame.minX, y: window.frame.maxY - size.height)
        window.setFrame(CGRect(origin: origin, size: size), display: true, animate: window.isVisible)
    }
}

struct LoginSwitch: View {
    var blocker: Blocker

    var body: some View {
        Toggle(isOn: Binding(get: { blocker.opensAtLogin }, set: { blocker.openAtLogin($0) })) {
            Text("Open at login")
            Text(blocker.edition.withoutLogin)
        }
    }
}

struct GeneralSettings: View {
    static let showsStatusItem = "showsStatusItem"

    var blocker: Blocker
    @AppStorage(showsStatusItem) private var showsStatusItem = true
    @State private var isRemoving = false

    var body: some View {
        Form {
            Section {
                LoginSwitch(blocker: blocker)
                Toggle(isOn: $showsStatusItem) {
                    Text("Show in the system bar")
                    Text(
                        "When you close the window, \(blocker.edition.name) stays in the system bar and leaves the Dock."
                    )
                }
            }
            if blocker.edition.choosesBrowsers {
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
                                    get: { !blocker.switchedOff.contains(name) },
                                    set: { blocker.cover(name, $0) }
                                ))
                        }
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
                        "Refuses cookies where it can, and hides banners that only accept. Needs ad150’s extension in \(blocker.edition.choosesBrowsers ? "each browser" : "Safari")."
                    )
                    .font(.callout).fontWeight(.regular).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                }
            }
            if blocker.edition.isRemovable {
                Section {
                    LabeledContent {
                        if blocker.state == .removing {
                            ProgressView().controlSize(.small)
                        } else if !blocker.isRemoved {
                            Button("Remove…", role: .destructive) { isRemoving = true }
                        }
                    } label: {
                        Text(blocker.isRemoved ? "ad150 is removed" : "Remove ad150 from this Mac")
                        Text(
                            blocker.isRemoved
                                ? "You can delete the app now."
                                : "Takes away its filter and its certificate. Then you can delete the app.")
                    }
                }
            }
            if let promo = blocker.edition.promo { Section { promo(.settings) } }
            Section {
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
        .fixedSize(horizontal: false, vertical: true)
    }
}
