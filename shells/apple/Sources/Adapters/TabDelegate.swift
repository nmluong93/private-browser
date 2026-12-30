import AppKit
import CoreBindings
import WebKit

/// What a page asks of the app's window.
@MainActor
public protocol PageHost: AnyObject {
    // `frame` is the site of the frame that speaks, nil for the page itself.
    func alert(tab: UInt64, frame: String?, message: String, canMute: Bool) async -> Bool
    func confirm(tab: UInt64, frame: String?, message: String, canMute: Bool) async
        -> (ok: Bool, mute: Bool)
    func prompt(tab: UInt64, frame: String?, message: String, initial: String?, canMute: Bool)
        async -> (text: String?, mute: Bool)
    func chooseFiles(tab: UInt64, several: Bool, folders: Bool) async -> [URL]?
    func signIn(tab: UInt64, host: String, secure: Bool) async -> URLCredential?
    func mayCapture(tab: UInt64, kinds: [PermissionKind]) async -> Bool
    /// Takes over a file the page sends.
    func onDownload(_ download: WKDownload, tab: UInt64)
    /// The page now fills the screen: say so, or it could draw a false
    /// address bar.
    func onFullScreen(tab: UInt64, on screen: NSScreen?)
}

/// Turns WebKit's callbacks for one tab into engine events.
@MainActor
final class TabDelegate: NSObject, WKNavigationDelegate {
    unowned let tab: WebKitTab
    unowned let engine: WebKitEngine
    private var watches: [NSKeyValueObservation] = []

    init(tab: WebKitTab, engine: WebKitEngine) {
        self.tab = tab
        self.engine = engine
        super.init()
        tab.view.navigationDelegate = self
        tab.view.uiDelegate = self
        watch(\.estimatedProgress) { me in
            guard me.tab.currentLoad != nil, !me.tab.failed else { return }
            let percent = UInt8(min(100, max(0, me.tab.view.estimatedProgress * 100)))
            me.engine.report(.progress(tab: me.tab.id, percent: percent))
        }
        watch(\.title) { me in
            // While a load has no page yet, this is still the old title.
            guard let title = me.tab.view.title, !title.isEmpty, !me.tab.failed else { return }
            me.engine.report(.titleChanged(tab: me.tab.id, title: title))
        }
        watch(\.canGoBack) { $0.historyMoved() }
        watch(\.canGoForward) { $0.historyMoved() }
        watch(\.fullscreenState) { me in
            guard me.tab.view.fullscreenState == .enteringFullscreen else { return }
            me.engine.host?.onFullScreen(tab: me.tab.id, on: me.tab.view.window?.screen)
        }
        watch(\.url) { me in
            // WebKit changes this first, then tells that a load started:
            // look after that.
            DispatchQueue.main.async { [weak me] in me?.pageMovedItself() }
        }
    }

    func detach() {
        watches.forEach { $0.invalidate() }
        watches = []
        tab.view.navigationDelegate = nil
        tab.view.uiDelegate = nil
    }

    private func watch<T>(_ path: KeyPath<WKWebView, T>, _ act: @escaping @MainActor (TabDelegate) -> Void) {
        let view: WKWebView = tab.view
        watches.append(view.observe(path) { [weak self] _, _ in
            MainActor.assumeIsolated { if let self { act(self) } }
        })
    }

    private func historyMoved() {
        engine.reportHistory(tab)
        pageMovedItself()
    }

    /// The page may have changed its own address without a load. The view's
    /// `url` also changes to an address that is only loading, which must
    /// never be shown over the old page: ask the page itself, and accept
    /// nothing outside its origin.
    private func pageMovedItself() {
        guard !tab.provisional, !tab.failed, tab.pageUrl != nil, tab.view.url != tab.pageUrl
        else { return }
        tab.view.evaluateJavaScript("location.href", in: nil, in: .defaultClient) {
            [weak self] result in
            guard let self, !self.tab.provisional, !self.tab.failed,
                let page = self.tab.pageUrl, case .success(let value) = result,
                let now = (value as? String).flatMap(URL.init(string:)),
                now != page, sameOrigin(now, page)
            else { return }
            self.show(now)
        }
    }

    private func show(_ url: URL) {
        tab.pageUrl = url
        tab.url = url.absoluteString
        engine.report(.urlChanged(tab: tab.id, url: url.absoluteString))
    }

    /// The error page stands under `url`, the address that failed.
    private func fail(_ url: String?, _ kind: LoadErrorKind) {
        tab.failed = true
        tab.refused = kind == .dangerousSite
        tab.awaitingStart = false
        tab.provisional = false
        if let url {
            tab.url = url
            engine.report(.loadingUrl(tab: tab.id, url: url))
        }
        engine.report(.loadFailed(tab: tab.id, error: kind))
        engine.reportHistory(tab)
    }

    // ---- before a load

    func webView(
        _ webView: WKWebView,
        decidePolicyFor action: WKNavigationAction,
        preferences: WKWebpagePreferences,
        decisionHandler: @escaping @MainActor (WKNavigationActionPolicy, WKWebpagePreferences) -> Void
    ) {
        preferences.preferredContentMode = tab.desktop ? .desktop : .recommended
        decisionHandler(policy(for: action), preferences)
    }

    private func policy(for action: WKNavigationAction) -> WKNavigationActionPolicy {
        guard let url = action.request.url else { return .cancel }
        // A new window: decided in createWebViewWith.
        guard let frame = action.targetFrame else { return .allow }
        if action.shouldPerformDownload {
            let safe = mayDownload(
                url, httpsOnly: engine.httpsOnly, httpAllowedHost: tab.httpHost
            )
            return safe && !engine.refuses(url, in: tab) ? .download : .cancel
        }
        guard frame.isMainFrame else {
            // A dangerous page inside another one stays empty.
            return frameMayLoad(url) && !engine.refuses(url, in: tab) ? .allow : .cancel
        }

        let address = url.absoluteString
        let fromCore = tab.awaitingStart && address == tab.requestedUrl
        // Before the page shows, only a server sends it elsewhere.
        let redirect = tab.provisional && !tab.awaitingStart
        // Back to a page the user chose to open without HTTPS.
        if action.navigationType == .backForward, url.scheme == "http",
            let host = url.host()?.lowercased(), tab.httpChosen.contains(host)
        {
            tab.httpHost = host
        }
        let sorted = sortMainLoad(
            url: url,
            fromCore: fromCore,
            redirect: redirect,
            userGesture: action.navigationType == .linkActivated,
            httpsOnly: engine.httpsOnly,
            httpAllowedHost: tab.httpHost
        )
        switch sorted {
        case .proceed:
            // Asked for every page: typed, clicked or redirected to.
            if engine.refuses(url, in: tab) {
                tab.replaced = true
                fail(address, .dangerousSite)
                return .cancel
            }
            guard !fromCore, action.request.httpMethod ?? "GET" == "GET",
                action.navigationType == .linkActivated || action.navigationType == .other,
                let clean = engine.events?.cleanLink(
                    tab: tab.id, url: address, source: tab.pageUrl?.absoluteString ?? ""
                )
            else { return .allow }
            tab.replaced = true
            engine.events?.onNavigateRequested(tab: tab.id, url: clean)
        case .askCore:
            tab.replaced = true
            engine.events?.onNavigateRequested(tab: tab.id, url: address)
        case .httpsUnavailable:
            tab.replaced = true
            // Under its HTTPS address, as when the core upgrades a page
            // itself: "open without security" starts from it.
            fail(secureAddress(url), .httpsUnavailable)
        case .externalApp:
            openOtherApp(url)
        case .refuse:
            break
        }
        return .cancel
    }

    /// Pages can click their own links, so the user is asked each time, and
    /// a page that got a no may not ask again.
    private func openOtherApp(_ url: URL) {
        guard !tab.appQuestion, let events = engine.events else { return }
        tab.appQuestion = true
        let page = tab.commits
        Task { [tab] in
            let opened = await events.onExternalLink(tab: tab.id, url: url)
            if opened || tab.commits != page { tab.appQuestion = false }
        }
    }

    func webView(
        _ webView: WKWebView,
        decidePolicyFor response: WKNavigationResponse,
        decisionHandler: @escaping @MainActor (WKNavigationResponsePolicy) -> Void
    ) {
        let field = (response.response as? HTTPURLResponse)?
            .value(forHTTPHeaderField: "Content-Disposition")
        let attached = field?.lowercased().hasPrefix("attachment") ?? false
        let unreadable = response.isForMainFrame && !response.canShowMIMEType
        decisionHandler(attached || unreadable ? .download : .allow)
    }

    func webView(
        _ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload
    ) {
        engine.host?.onDownload(download, tab: tab.id)
    }

    func webView(
        _ webView: WKWebView, navigationResponse: WKNavigationResponse,
        didBecome download: WKDownload
    ) {
        engine.host?.onDownload(download, tab: tab.id)
    }

    func webView(
        _ webView: WKWebView,
        didReceive challenge: URLAuthenticationChallenge,
        completionHandler: @escaping @MainActor (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
    ) {
        let space = challenge.protectionSpace
        let passwords = [
            NSURLAuthenticationMethodHTTPBasic, NSURLAuthenticationMethodHTTPDigest,
        ]
        // Certificates are the system's to judge, never the user's.
        guard passwords.contains(space.authenticationMethod) else {
            return completionHandler(.performDefaultHandling, nil)
        }
        if challenge.previousFailureCount == 0,
            let known = engine.signIn(for: space, isPrivate: tab.isPrivate)
        {
            return completionHandler(.useCredential, known)
        }
        guard challenge.previousFailureCount < 3, let host = engine.host else {
            return completionHandler(.cancelAuthenticationChallenge, nil)
        }
        let id = tab.id
        let engine = engine
        let isPrivate = tab.isPrivate
        Task {
            let answer = await host.signIn(
                tab: id, host: space.host, secure: space.receivesCredentialSecurely
            )
            if let answer { engine.remember(answer, for: space, tab: id, isPrivate: isPrivate) }
            completionHandler(answer == nil ? .cancelAuthenticationChallenge : .useCredential, answer)
        }
    }

    // ---- during a load

    func webView(_ webView: WKWebView, didStartProvisionalNavigation navigation: WKNavigation?) {
        tab.currentLoad = navigation
        tab.provisional = true
        tab.failed = false
        tab.refused = false
        tab.mustLoad = false
        tab.replaced = false
        tab.search = nil
        if navigation != nil, navigation === tab.coreLoad {
            tab.awaitingStart = false
        } else if let url = webView.url {
            // The page's own idea: the tab must not show the new address
            // over the old page.
            engine.report(.loadingUrl(tab: tab.id, url: url.absoluteString))
        }
        engine.report(.loadStarted(tab: tab.id))
    }

    func webView(_ webView: WKWebView, didCommit navigation: WKNavigation?) {
        tab.currentLoad = navigation
        tab.provisional = false
        tab.commits += 1
        tab.appQuestion = false
        tab.dialogs = 0
        tab.dialogsMuted = false
        guard let url = webView.url else { return engine.reportHistory(tab) }
        // For an address it refuses, such as one with a blocked port, WebKit
        // shows an empty page and reports no error.
        if url.absoluteString == "about:blank", navigation != nil, navigation === tab.coreLoad,
            let wanted = tab.requestedUrl, wanted != "about:blank"
        {
            tab.pageUrl = nil
            return fail(wanted, .other)
        }
        show(url)
        engine.reportHistory(tab)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation?) {
        ended(navigation)
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation?, withError error: any Error) {
        // The page is on screen, if not complete.
        ended(navigation)
    }

    func webView(
        _ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation?,
        withError error: any Error
    ) {
        guard navigation === tab.currentLoad else { return }
        tab.provisional = false
        let error = error as NSError
        if isInterruption(error) { return ended(navigation) }
        let failing = error.userInfo[NSURLErrorFailingURLErrorKey] as? URL
        fail(failing?.absoluteString ?? tab.requestedUrl, loadErrorKind(error))
    }

    /// The load is over; the old page's load may also have made way for the
    /// one the core asked for.
    private func ended(_ navigation: WKNavigation?) {
        guard navigation === tab.currentLoad, !tab.awaitingStart, !tab.replaced, !tab.failed
        else { return }
        engine.report(.loadFinished(tab: tab.id))
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        tab.mustLoad = true
        // What a retry loads.
        fail(tab.url, .other)
    }
}

/// The site of a frame inside the page; nil for the page itself.
@MainActor
private func speaker(_ frame: WKFrameInfo) -> String? {
    frame.isMainFrame ? nil : frame.securityOrigin.host
}

// MARK: - Windows, dialogs, files and devices

extension TabDelegate: WKUIDelegate {
    // The core numbers tabs, so the new page opens as a tab of its own,
    // without a link back to the page that opened it.
    func webView(
        _ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
        for action: WKNavigationAction, windowFeatures: WKWindowFeatures
    ) -> WKWebView? {
        guard let url = action.request.url else { return nil }
        if isWebAddress(url) {
            engine.events?.onNewTabRequested(url: url.absoluteString, private: tab.isPrivate)
        } else if action.navigationType == .linkActivated,
            sortMainLoad(
                url: url, fromCore: false, redirect: false, userGesture: true, httpsOnly: true,
                httpAllowedHost: nil
            ) == .externalApp
        {
            openOtherApp(url)
        }
        return nil
    }

    func webView(
        _ webView: WKWebView, runJavaScriptAlertPanelWithMessage message: String,
        initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor () -> Void
    ) {
        guard let host = nextDialog() else { return completionHandler() }
        Task { [tab] in // closed tabs must stay valid until the answer
            let mute = await host.alert(
                tab: tab.id, frame: speaker(frame), message: message, canMute: tab.dialogs > 1
            )
            tab.dialogsMuted = mute
            completionHandler()
        }
    }

    func webView(
        _ webView: WKWebView, runJavaScriptConfirmPanelWithMessage message: String,
        initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor (Bool) -> Void
    ) {
        guard let host = nextDialog() else { return completionHandler(false) }
        Task { [tab] in
            let a = await host.confirm(
                tab: tab.id, frame: speaker(frame), message: message, canMute: tab.dialogs > 1
            )
            tab.dialogsMuted = a.mute
            completionHandler(a.ok)
        }
    }

    func webView(
        _ webView: WKWebView, runJavaScriptTextInputPanelWithPrompt prompt: String,
        defaultText: String?, initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor (String?) -> Void
    ) {
        guard let host = nextDialog() else { return completionHandler(nil) }
        Task { [tab] in
            let a = await host.prompt(
                tab: tab.id, frame: speaker(frame), message: prompt, initial: defaultText,
                canMute: tab.dialogs > 1
            )
            tab.dialogsMuted = a.mute
            completionHandler(a.text)
        }
    }

    /// Nil once the user has had enough of this page's dialogs.
    private func nextDialog() -> PageHost? {
        guard !tab.dialogsMuted else { return nil }
        tab.dialogs += 1
        return engine.host
    }

    func webView(
        _ webView: WKWebView, runOpenPanelWith parameters: WKOpenPanelParameters,
        initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor ([URL]?) -> Void
    ) {
        guard let host = engine.host else { return completionHandler(nil) }
        let id = tab.id
        Task {
            completionHandler(await host.chooseFiles(
                tab: id, several: parameters.allowsMultipleSelection,
                folders: parameters.allowsDirectories
            ))
        }
    }

    func webView(
        _ webView: WKWebView, requestMediaCapturePermissionFor origin: WKSecurityOrigin,
        initiatedByFrame frame: WKFrameInfo, type: WKMediaCaptureType,
        decisionHandler: @escaping @MainActor (WKPermissionDecision) -> Void
    ) {
        let kinds: [PermissionKind]
        switch type {
        case .camera: kinds = [.camera]
        case .microphone: kinds = [.microphone]
        case .cameraAndMicrophone: kinds = [.camera, .microphone]
        @unknown default: return decisionHandler(.deny)
        }
        // The question names the page, and a remembered yes is the page's: a
        // frame from another origin may use neither.
        guard let host = engine.host, let page = tab.pageUrl,
            [origin, frame.securityOrigin].allSatisfy({
                isOrigin(scheme: $0.`protocol`, host: $0.host, port: $0.port, of: page)
            })
        else { return decisionHandler(.deny) }
        let id = tab.id
        Task { decisionHandler(await host.mayCapture(tab: id, kinds: kinds) ? .grant : .deny) }
    }
}
