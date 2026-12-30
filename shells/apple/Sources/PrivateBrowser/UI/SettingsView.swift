import CoreBindings
import SwiftUI

struct SettingsView: View {
    @Environment(Browser.self) private var browser

    var body: some View {
        Form {
            Section {
                Picker("Search with", selection: value(\.searchEngine)) {
                    // Names, the same in every language.
                    Text(verbatim: "DuckDuckGo").tag(SearchEngineKind.duckDuckGo)
                    Text(verbatim: "Startpage").tag(SearchEngineKind.startpage)
                    Text(verbatim: "Brave Search").tag(SearchEngineKind.braveSearch)
                    Text(verbatim: "Mojeek").tag(SearchEngineKind.mojeek)
                }
                Picker("Theme", selection: Binding(
                    get: { browser.theme }, set: { browser.setTheme($0) }
                )) {
                    Text("Same as the Mac").tag(ThemeKind.system)
                    Text("Light").tag(ThemeKind.light)
                    Text("Dark").tag(ThemeKind.dark)
                }
            }
            Section("Privacy") {
                toggle("Secure connections only", "Asks before opening a site without HTTPS", \.httpsOnly)
                toggle("Clean links", "Removes tracking codes from addresses", \.stripTrackingParams)
                toggle("Ask sites not to sell my data", "Sends the Global Privacy Control signal", \.sendGpc)
                toggle("Hide cookie banners", nil, \.hideCookieBanners)
                if browser.shieldsUpdating {
                    HStack {
                        ProgressView().controlSize(.small)
                        Text("Updating the blocker…").foregroundStyle(.secondary)
                    }
                }
            }
            Section("Browsing data") {
                Picker("Keep history for", selection: history) {
                    Text("One day").tag(HistoryRetentionKind.oneDay)
                    Text("One week").tag(HistoryRetentionKind.oneWeek)
                    Text("30 days").tag(HistoryRetentionKind.oneMonth)
                    Text("90 days").tag(HistoryRetentionKind.threeMonths)
                    Text("One year").tag(HistoryRetentionKind.oneYear)
                    Text("Until I clear it").tag(HistoryRetentionKind.forever)
                }
                Picker("Close unused tabs", selection: value(\.closeInactiveTabs)) {
                    Text("Never").tag(TabRetentionKind.never)
                    Text("After a day").tag(TabRetentionKind.oneDay)
                    Text("After a week").tag(TabRetentionKind.oneWeek)
                    Text("After 30 days").tag(TabRetentionKind.oneMonth)
                }
                toggle("Burn on exit", "Erases browsing data when you quit", \.clearOnExit)
            }
            Section {
                Text("Built on Apple WebKit. Filter lists: EasyList, EasyPrivacy and EasyList Cookie List by the EasyList authors (GPL 3.0 or CC BY-SA 3.0); uBlock filters by the uBlock Origin authors, AdGuard Mobile Ads filter by AdGuard and ABPVN List by ABPVN (GPL 3.0). Dangerous sites: Threat Intelligence Feeds by HaGeZi (GPL 3.0).")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
        .frame(width: Space.text)
        .disabled(browser.core == nil)
        .preferredColorScheme(browser.theme.colorScheme)
    }

    private func value<T>(_ path: WritableKeyPath<PolicyInfo, T>) -> Binding<T> {
        Binding(
            get: { browser.policy[keyPath: path] },
            set: { now in
                var policy = browser.policy
                policy[keyPath: path] = now
                browser.setPolicy(policy)
            }
        )
    }

    /// Keeping history for less time deletes pages: ask first.
    private var history: Binding<HistoryRetentionKind> {
        Binding(
            get: { browser.policy.historyRetention },
            set: { now in
                var policy = browser.policy
                policy.historyRetention = now
                Task {
                    if browser.core?.policyShortensHistory(policy: policy) == true {
                        guard await browser.dialogs.confirmShorterHistory() else { return }
                    }
                    browser.setPolicy(policy)
                }
            }
        )
    }

    private func toggle(
        _ title: LocalizedStringKey, _ detail: LocalizedStringKey?,
        _ path: WritableKeyPath<PolicyInfo, Bool>
    ) -> some View {
        Toggle(isOn: value(path)) {
            Text(title)
            if let detail { Text(detail) }
        }
    }
}
