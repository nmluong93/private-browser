import CoreBindings
import SwiftUI

struct ToolbarRow: View {
    @Environment(Browser.self) private var browser
    @Environment(\.theme) private var theme
    let address: AddressModel
    @State private var shieldsOpen = false
    @State private var bookmarked = false

    private var tab: TabInfo? { browser.active }

    var body: some View {
        HStack(spacing: Space.tiny) {
            BarButton("Back", "chevron.backward") { with { .goBack(tab: $0) } }
                .disabled(tab?.canGoBack != true)
            BarButton("Forward", "chevron.forward") { with { .goForward(tab: $0) } }
                .disabled(tab?.canGoForward != true)
            if tab?.loading == true {
                BarButton("Stop loading", "xmark") { with { .stop(tab: $0) } }
            } else {
                BarButton("Reload", "arrow.clockwise") { with { .reload(tab: $0) } }
                    .disabled(tab?.url == nil)
            }
            field
            menu
        }
        .padding(.horizontal, Space.small)
        .frame(height: Space.toolbar)
    }

    private var field: some View {
        let url = tab?.url
        return HStack(spacing: Space.small) {
            shield
            if url?.hasPrefix("http://") == true {
                Label("Not secure", systemImage: "lock.open")
                    .foregroundStyle(.red).font(.callout)
            }
            AddressField(
                browser: browser, address: address, tab: tab?.id, url: url ?? "",
                host: url.flatMap { displayHost(url: $0) } ?? "",
                placeholder: browser.isPrivate
                    ? String(localized: "Search privately")
                    : String(localized: "Search or type an address"),
                focus: browser.focusAddress
            )
            if let url, tab?.loadError == nil {
                BarButton(
                    bookmarked ? "Remove bookmark" : "Add bookmark",
                    bookmarked ? "bookmark.fill" : "bookmark"
                ) {
                    let title = tab?.title
                    Task { await browser.setBookmark(url, title: title, on: !bookmarked) }
                }
            }
        }
        .padding(.horizontal, Space.small)
        .frame(height: Space.control + Space.tiny)
        .background(theme.field, in: RoundedRectangle(cornerRadius: Space.corner))
        .task(id: "\(url ?? "") \(browser.revision)") {
            guard let url else { return bookmarked = false }
            bookmarked = await browser.withData { try $0.isBookmarked(url: url) } ?? false
        }
    }

    private var shield: some View {
        let on = tab.flatMap { browser.shields($0.id) }?.enabled ?? true
        let failed = browser.shieldsFailed || browser.warningsFailed
        let title: LocalizedStringKey =
            failed ? "Protection is not complete" : on ? "Shields on" : "Shields off for this site"
        return BarButton(
            title, failed ? "exclamationmark.shield" : on ? "shield.lefthalf.filled" : "shield.slash"
        ) { shieldsOpen = true }
            .foregroundStyle(failed ? AnyShapeStyle(.red) : AnyShapeStyle(.tint))
            .popover(isPresented: $shieldsOpen) { ShieldsPanel(isOpen: $shieldsOpen) }
    }

    private var menu: some View {
        Menu {
            Button("New Private Tab") { browser.newTab(private: true) }
            Button("Find in Page…") { browser.openFind() }.disabled(tab?.url == nil)
            Divider()
            Button("Bookmarks") { browser.panel = .bookmarks }
            Button("History") { browser.panel = .history }
            SettingsLink { Text("Settings…") }
            Divider()
            Button("Burn Browsing Data…", role: .destructive) {
                Task { if await browser.dialogs.confirmBurn() { await browser.burn() } }
            }
        } label: {
            Image(systemName: "ellipsis.circle")
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .help("Menu")
        .accessibilityLabel("Menu")
    }

    private func with(_ command: (UInt64) -> BrowserCommand) {
        if let id = tab?.id { browser.dispatch(command(id)) }
    }
}

private struct ShieldsPanel: View {
    @Environment(Browser.self) private var browser
    @Binding var isOpen: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: Space.small) {
            if browser.shieldsFailed || browser.warningsFailed {
                Label(Words.shieldsFailed, systemImage: "exclamationmark.triangle")
            }
            if let tab = browser.active, let url = tab.url, let host = displayHost(url: url) {
                Text(host).font(.headline)
                if tab.private {
                    Text("To change shields for this site, open it in a normal tab.")
                } else if let status = browser.shields(tab.id), status.canToggle {
                    Toggle("Block ads and trackers here", isOn: Binding(
                        get: { status.enabled },
                        set: { on in Task { await browser.setShields(tab.id, enabled: on) } }
                    ))
                    .toggleStyle(.switch)
                    .disabled(browser.shieldsUpdating)
                    Text("Turn off only if the page does not work")
                        .font(.callout).foregroundStyle(.secondary)
                }
                if !tab.private {
                    Divider()
                    Button("Forget This Site") {
                        isOpen = false
                        Task { await browser.forgetSite(url) }
                    }
                    .help("Erases its cookies, history and permissions")
                }
            } else {
                Text("Ads and trackers are blocked on every page you open.")
            }
            if browser.shieldsUpdating {
                HStack {
                    ProgressView().controlSize(.small)
                    Text("Updating the blocker…").foregroundStyle(.secondary)
                }
            }
        }
        .padding(Space.medium)
        .frame(width: Space.panel)
    }
}

struct FindBar: View {
    @Environment(Browser.self) private var browser
    @State private var query = ""
    @FocusState private var focused: Bool

    var body: some View {
        HStack(spacing: Space.small) {
            TextField("Find in page", text: $query)
                .textFieldStyle(.roundedBorder)
                .frame(maxWidth: Space.panel)
                .focused($focused)
                .onSubmit { with { .findNext(tab: $0) } }
                .onChange(of: query) { _, now in with { .findInPage(tab: $0, query: now) } }
                .onExitCommand { browser.closeFind() }
            if let find = browser.active?.find, !find.query.isEmpty, find.total == 0 {
                Text("No matches").foregroundStyle(.secondary)
            }
            BarButton("Previous match", "chevron.up") { with { .findPrevious(tab: $0) } }
            BarButton("Next match", "chevron.down") { with { .findNext(tab: $0) } }
            Spacer()
            BarButton("Close find", "xmark") { browser.closeFind() }
        }
        .padding(Space.small)
        .onAppear { focused = true }
        .onChange(of: browser.focusFind) { focused = true }
    }

    private func with(_ command: (UInt64) -> BrowserCommand) {
        if let id = browser.snapshot.active { browser.dispatch(command(id)) }
    }
}
