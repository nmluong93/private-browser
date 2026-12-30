import CoreBindings
import SwiftUI

struct TabStrip: View {
    @Environment(Browser.self) private var browser

    var body: some View {
        HStack(spacing: Space.small) {
            if browser.isPrivate {
                Label("Private", systemImage: "hand.raised.fill")
                    .font(.callout.weight(.semibold))
                    .foregroundStyle(.tint)
            }
            ScrollViewReader { scroll in
                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(spacing: Space.tiny) {
                        ForEach(browser.modeTabs, id: \.id) { TabItem(tab: $0) }
                    }
                }
                .onChange(of: browser.snapshot.active) { _, now in
                    if let now { scroll.scrollTo(now) }
                }
            }
            BarButton("New tab", "plus") { browser.newTab(private: browser.isPrivate) }
            if browser.otherModeCount > 0 {
                Button { browser.switchMode() } label: {
                    Label(
                        "\(browser.otherModeCount)",
                        systemImage: browser.isPrivate ? "macwindow" : "hand.raised.fill"
                    )
                }
                .help(browser.isPrivate ? "Show your other tabs" : "Show your private tabs")
                .accessibilityLabel(
                    browser.isPrivate ? "Show your other tabs" : "Show your private tabs"
                )
            }
        }
        .padding(.leading, Space.windowButtons)
        .padding(.trailing, Space.small)
        .frame(height: Space.tabRow)
    }
}

private struct TabItem: View {
    @Environment(Browser.self) private var browser
    @Environment(\.theme) private var theme
    let tab: TabInfo
    @State private var hovering = false

    private var isActive: Bool { browser.snapshot.active == tab.id }
    private var name: String {
        tab.title ?? tab.url.flatMap { displayHost(url: $0) } ?? Words.newTab
    }

    var body: some View {
        HStack(spacing: Space.tiny) {
            Button { browser.dispatch(.activateTab(tab: tab.id)) } label: {
                HStack(spacing: Space.tiny) {
                    if tab.loading {
                        ProgressView().controlSize(.mini)
                    } else if tab.pinned {
                        Image(systemName: "pin.fill").imageScale(.small)
                    }
                    Text(name).lineLimit(1)
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(name)
            .accessibilityAddTraits(isActive ? .isSelected : [])
            if hovering || isActive {
                Button { browser.dispatch(.closeTab(tab: tab.id)) } label: {
                    Image(systemName: "xmark").imageScale(.small)
                }
                .buttonStyle(.borderless)
                .accessibilityLabel("Close \(name)")
            }
        }
        .padding(.horizontal, Space.small)
        .frame(minWidth: Space.tabMin, maxWidth: Space.tabMax, minHeight: Space.control)
        .background(
            isActive ? theme.field : .clear, in: RoundedRectangle(cornerRadius: Space.corner)
        )
        .opacity(tab.discarded ? 0.7 : 1)
        .onHover { hovering = $0 }
        .help(name)
        .contextMenu {
            Button(tab.pinned ? "Unpin Tab" : "Pin Tab") {
                browser.dispatch(.setTabPinned(tab: tab.id, pinned: !tab.pinned))
            }
            Button("Duplicate Tab") { browser.dispatch(.duplicateTab(tab: tab.id)) }
            Divider()
            Button("Close Tab") { browser.dispatch(.closeTab(tab: tab.id)) }
            Button("Close Other Tabs") { browser.dispatch(.closeOtherTabs(tab: tab.id)) }
            Button("Close Tabs to the Right") { browser.dispatch(.closeTabsToRight(tab: tab.id)) }
        }
    }
}
