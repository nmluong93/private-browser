import CoreBindings
import Foundation
import WebKit

/// What the engine tells the app.
@MainActor
public protocol EngineEvents: AnyObject {
    func onEngineEvent(_ event: EngineEventInfo)
    /// A page wants an address the core must decide on: dispatch
    /// `navigateFromPage`.
    func onNavigateRequested(tab: UInt64, url: String)
    /// A page opens `url` in a new tab.
    func onNewTabRequested(url: String, private: Bool)
    /// A phone or mail link clicked in `tab`.
    /// Asks the user first. Returns whether it was opened.
    func onExternalLink(tab: UInt64, url: URL) async -> Bool
    /// The address to load instead of `url`, if tracking codes come off it.
    func cleanLink(tab: UInt64, url: String, source: String) -> String?
}

/// `EnginePort` on WKWebView. Every method runs on the main thread, as
/// WebKit requires; the app calls the core from there only.
public final class WebKitEngine: EngineAdapter, @unchecked Sendable {
    @MainActor private var tabs: [UInt64: WebKitTab] = [:]
    @MainActor private var privateStore: WKWebsiteDataStore?
    @MainActor private var sendGpc = true
    @MainActor var httpsOnly = true
    /// Loads wait here until request blocking is in place.
    @MainActor private var heldLoads: [@MainActor () -> Void]? = []

    /// Site passwords typed since the start. WebKit would keep them itself
    /// until the app quits, even through a Burn.
    @MainActor private var signIns: [SignIn: URLCredential] = [:]

    private struct SignIn: Hashable {
        let space: URLProtectionSpace
        let isPrivate: Bool
    }

    let blocker: ContentBlocker
    /// Knows the dangerous sites. Its list is ready before `releaseLoads`.
    @MainActor public var guardian: SiteGuard?
    @MainActor public weak var events: EngineEvents?
    @MainActor public weak var host: PageHost?
    /// The last deletion of website data; a Burn waits for it.
    @MainActor public private(set) var lastClear: Task<Void, Never>?

    public init(blocker: ContentBlocker) {
        self.blocker = blocker
    }

    // ---- the app

    /// Request blocking is in place: start the loads that waited.
    @MainActor
    public func releaseLoads() {
        let held = heldLoads ?? []
        heldLoads = nil
        held.forEach { $0() }
    }

    /// The view to show for `id`, or nil for a tab without a page.
    @MainActor public func view(_ id: UInt64) -> WKWebView? { tabs[id]?.view }

    /// The top page really on screen in `id`: the one that asks for things.
    @MainActor
    public func pageUrl(_ id: UInt64) -> String? { tabs[id]?.pageUrl?.absoluteString }

    // ---- the port

    public func capabilities() -> EngineCapabilitiesInfo {
        EngineCapabilitiesInfo(
            perRequestBlocking: false,
            declarativeRules: true,
            customDns: false,
            privateSessions: true,
            tabAudio: false
        )
    }

    public func openTab(id: UInt64, `private` isPrivate: Bool) throws {
        MainActor.assumeIsolated {
            guard tabs[id] == nil else { return }
            let tab = WebKitTab(
                id: id, isPrivate: isPrivate, configuration: configuration(isPrivate)
            )
            tab.delegate = TabDelegate(tab: tab, engine: self)
            tabs[id] = tab
        }
    }

    public func closeTab(id: UInt64) throws {
        try onTab(id) { tab in
            tabs[id] = nil
            tab.delegate?.detach()
            tab.view.stopLoading()
            tab.view.removeFromSuperview()
            // The last private tab takes its cookies with it.
            if tab.isPrivate, !tabs.values.contains(where: \.isPrivate) {
                privateStore = nil
                signIns = signIns.filter { !$0.key.isPrivate }
            }
        }
    }

    public func loadUrl(id: UInt64, url: String) throws {
        try onTab(id) { tab in
            guard let address = URL(string: url) else {
                throw AdapterError.Platform(reason: "address")
            }
            tab.httpHost = address.scheme == "http" ? address.host()?.lowercased() : nil
            if let host = tab.httpHost { tab.httpChosen.insert(host) }
            load(address, in: tab)
        }
    }

    public func goBack(id: UInt64) throws {
        try onTab(id) { tab in
            if tab.hidesPage, let page = tab.pageUrl?.absoluteString {
                // The error page goes; the last page is still behind it.
                tab.failed = false
                tab.url = page
                report(.urlChanged(tab: id, url: page))
                report(.loadFinished(tab: id))
                reportHistory(tab)
            } else if tab.view.canGoBack {
                tab.view.goBack()
            }
        }
    }

    public func goForward(id: UInt64) throws {
        try onTab(id) { tab in
            if tab.view.canGoForward { tab.view.goForward() }
        }
    }

    public func reload(id: UInt64) throws {
        try onTab(id) { tab in
            // WebKit would reload the page before the one that failed.
            if tab.failed || tab.mustLoad, let url = tab.url.flatMap(URL.init(string:)) {
                load(url, in: tab)
            } else if tab.view.url != nil {
                tab.view.reload()
            } else if let url = tab.url.flatMap(URL.init(string:)) {
                // The first load here was stopped.
                load(url, in: tab)
            }
        }
    }

    public func stop(id: UInt64) throws {
        try onTab(id) { tab in
            tab.awaitingStart = false
            tab.requestedUrl = nil
            if tab.refused, let page = tab.pageUrl {
                // Away from the warning, to the page behind it as it is now.
                tab.failed = false
                tab.refused = false
                report(.urlChanged(tab: id, url: page.absoluteString))
                reportHistory(tab)
            }
            if !tab.failed, let page = tab.pageUrl { tab.url = page.absoluteString }
            tab.view.stopLoading()
        }
    }

    public func applyPrivacy(settings: EnginePrivacyInfo) throws {
        MainActor.assumeIsolated {
            // WebKit always blocks third-party cookies; there is no public
            // way to allow them, so that setting has nothing to change.
            httpsOnly = settings.httpsOnly
            blocker.setUpgrades(settings.httpsOnly)
            guard sendGpc != settings.sendGpc else { return }
            sendGpc = settings.sendGpc
            for tab in tabs.values { addScripts(to: tab.view.configuration.userContentController) }
        }
    }

    public func clearWebsiteData() throws {
        MainActor.assumeIsolated {
            signIns = [:]
            lastClear = Task { @MainActor in
                await WKWebsiteDataStore.default().removeData(
                    ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(), modifiedSince: .distantPast
                )
            }
        }
    }

    public func clearSiteData(site: String) throws {
        let domain = registrableDomain(site: site)
        MainActor.assumeIsolated {
            signIns = [:]
            lastClear = Task { @MainActor in
                let store = WKWebsiteDataStore.default()
                let types = WKWebsiteDataStore.allWebsiteDataTypes()
                let records = await store.dataRecords(ofTypes: types).filter {
                    let name = $0.displayName.lowercased()
                    return name == domain || name == site || site.hasSuffix("." + name)
                        || name.hasSuffix("." + domain)
                }
                await store.removeData(ofTypes: types, for: records)
            }
        }
    }

    public func find(id: UInt64, request: FindRequestInfo) throws {
        try onTab(id) { tab in
            let step = WKFindConfiguration()
            switch request {
            case .start(let query):
                // From the top again, not from the last match.
                clearSelection(tab)
                tab.search = query
            case .next: break
            case .previous: step.backwards = true
            case .stop:
                if tab.search != nil { clearSelection(tab) }
                tab.search = nil
                return
            }
            guard let query = tab.search else { return }
            tab.view.find(query, configuration: step) { [weak self, weak tab] result in
                guard let self, let tab, tab.search == query else { return }
                // WebKit tells whether there is a match, not how many.
                let found: UInt32 = result.matchFound ? 1 : 0
                self.report(.findResult(tab: id, current: found, total: found))
            }
        }
    }

    public func setZoom(id: UInt64, percent: UInt16) throws {
        try onTab(id) { $0.view.pageZoom = CGFloat(percent) / 100 }
    }

    public func setMuted(id: UInt64, muted: Bool) throws {
        try onTab(id) { _ in throw AdapterError.Unsupported }
    }

    public func setDesktopMode(id: UInt64, desktop: Bool) throws {
        try onTab(id) { $0.desktop = desktop }
    }

    // ---- shared with the tab's delegate

    @MainActor
    func report(_ event: EngineEventInfo) {
        events?.onEngineEvent(event)
    }

    @MainActor
    func reportHistory(_ tab: WebKitTab) {
        report(.historyChanged(
            tab: tab.id, canGoBack: tab.canGoBack, canGoForward: tab.view.canGoForward
        ))
    }

    /// Whether `url` is a dangerous site the user has not chosen to open.
    @MainActor
    func refuses(_ url: URL, in tab: WebKitTab) -> Bool {
        guardian?.refuses(url: url.absoluteString, private: tab.isPrivate) == true
    }

    @MainActor
    func signIn(for space: URLProtectionSpace, isPrivate: Bool) -> URLCredential? {
        signIns[SignIn(space: space, isPrivate: isPrivate)]
    }

    @MainActor
    func remember(_ c: URLCredential, for space: URLProtectionSpace, tab: UInt64, isPrivate: Bool) {
        // Closed, perhaps by a Burn, while the user typed.
        guard tabs[tab] != nil else { return }
        signIns[SignIn(space: space, isPrivate: isPrivate)] = c
    }

    @MainActor
    private func load(_ url: URL, in tab: WebKitTab) {
        if heldLoads == nil, !tab.failed, !tab.mustLoad, !tab.provisional, let page = tab.pageUrl,
            isSameDocument(url, page)
        {
            // WebKit only scrolls, and reports no load.
            tab.awaitingStart = false
            tab.requestedUrl = nil
            tab.view.load(URLRequest(url: url))
            report(.loadFinished(tab: tab.id))
            return
        }
        // As WebKit writes it, to know the load again.
        tab.requestedUrl = url.absoluteString
        tab.url = url.absoluteString
        tab.awaitingStart = true
        let start: @MainActor () -> Void = { [weak self, weak tab] in
            // Closed, stopped or sent elsewhere while waiting.
            guard let self, let tab, self.tabs[tab.id] === tab, tab.awaitingStart,
                tab.requestedUrl == url.absoluteString
            else { return }
            var request = URLRequest(url: url)
            if self.sendGpc { request.setValue("1", forHTTPHeaderField: "Sec-GPC") }
            tab.coreLoad = tab.view.load(request)
        }
        if heldLoads != nil { heldLoads?.append(start) } else { start() }
    }

    @MainActor
    private func configuration(_ isPrivate: Bool) -> WKWebViewConfiguration {
        let c = WKWebViewConfiguration()
        if isPrivate {
            let store = privateStore ?? .nonPersistent()
            privateStore = store
            c.websiteDataStore = store
        }
        // Would send parts of addresses to Google or Apple (ADR 0036).
        c.preferences.isFraudulentWebsiteWarningEnabled = false
        c.preferences.isElementFullscreenEnabled = true
        c.preferences.javaScriptCanOpenWindowsAutomatically = false
        c.mediaTypesRequiringUserActionForPlayback = .audio
        c.applicationNameForUserAgent =
            safariName(system: ProcessInfo.processInfo.operatingSystemVersion)
        addScripts(to: c.userContentController)
        blocker.protect(c.userContentController)
        return c
    }

    @MainActor
    private func addScripts(to controller: WKUserContentController) {
        controller.removeAllUserScripts()
        guard sendGpc else { return }
        controller.addUserScript(WKUserScript(
            source: """
                Object.defineProperty(Navigator.prototype, 'globalPrivacyControl', \
                { get: () => true, configurable: true, enumerable: true });
                """,
            injectionTime: .atDocumentStart, forMainFrameOnly: false, in: .page
        ))
    }

    @MainActor
    private func clearSelection(_ tab: WebKitTab) {
        tab.view.evaluateJavaScript(
            "window.getSelection().removeAllRanges()", in: nil, in: .defaultClient
        )
    }

    private func onTab(_ id: UInt64, _ body: @MainActor (WebKitTab) throws -> Void) throws {
        try MainActor.assumeIsolated {
            guard let tab = tabs[id] else { throw AdapterError.UnknownTab(id: id) }
            try body(tab)
        }
    }
}
