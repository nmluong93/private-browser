import CoreBindings
import SwiftUI

/// A symbol, a title and advice in the middle of the page area.
struct Message<Actions: View>: View {
    @Environment(\.theme) private var theme
    let symbol: String
    let title: String
    let detail: String
    @ViewBuilder var actions: Actions

    var body: some View {
        VStack(spacing: Space.medium) {
            Image(systemName: symbol).font(.system(size: Space.symbol))
                .foregroundStyle(.tint).accessibilityHidden(true)
            Text(title).font(.title2.weight(.semibold))
            Text(detail).foregroundStyle(.secondary).multilineTextAlignment(.center)
                .frame(maxWidth: Space.text)
            actions
        }
        .padding(Space.large)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(theme.page)
    }
}

extension Message where Actions == EmptyView {
    init(symbol: String, title: String, detail: String) {
        self.init(symbol: symbol, title: title, detail: detail) { EmptyView() }
    }
}

struct StartPage: View {
    @Environment(Browser.self) private var browser

    var body: some View {
        if browser.isPrivate {
            Message(
                symbol: "hand.raised.fill",
                title: String(localized: "Private tab"),
                detail: String(localized: "Pages you open here are not kept in history, and their cookies go when you close your private tabs. Your network and the sites themselves can still see your visit.")
            )
        } else {
            Message(
                symbol: "shield.lefthalf.filled",
                title: String(localized: "Private Browser"),
                detail: browser.shieldsFailed || browser.warningsFailed
                    ? Words.shieldsFailed
                    : String(localized: "Ads and trackers are blocked on every page you open.")
            )
        }
    }
}

struct ErrorPage: View {
    @Environment(Browser.self) private var browser
    let tab: TabInfo
    let page: ErrorPageInfo

    var body: some View {
        let words = Words.loadError(page.error)
        Message(symbol: symbol, title: words.title, detail: words.advice) {
            HStack {
                if let second = page.secondary { button(second) }
                button(page.primary)
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
            }
        }
    }

    private var symbol: String {
        switch page.error {
        case .offline: "wifi.slash"
        case .insecureConnection, .httpsUnavailable: "lock.open"
        case .dangerousSite: "exclamationmark.octagon.fill"
        default: "exclamationmark.triangle"
        }
    }

    private func button(_ action: ErrorActionKind) -> some View {
        switch action {
        case .retry: Button("Try Again") { browser.dispatch(.reload(tab: tab.id)) }
        case .goBack: Button("Back") { browser.dispatch(.goBack(tab: tab.id)) }
        case .closeTab: Button("Close Tab") { browser.dispatch(.closeTab(tab: tab.id)) }
        case .continueOverHttp:
            Button("Open Without Security") { browser.continueOverHttp(tab.id) }
        case .returnToPage: Button("Back") { browser.dispatch(.stop(tab: tab.id)) }
        case .openDangerousSite:
            Button("Open It Anyway") { browser.openDangerousSite(tab.id) }
        }
    }
}
