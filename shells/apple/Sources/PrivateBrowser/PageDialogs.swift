import Adapters
import AppKit
import CoreBindings
import WebKit

/// Everything a page may ask the user, as sheets on the window. Only the
/// tab on screen may ask, and each sheet names the site that is really
/// there.
@MainActor
final class PageDialogs: NSObject {
    weak var browser: Browser?
    weak var window: NSWindow?
    private var askingToSave = false

    private func site(_ tab: UInt64) -> String? {
        guard let browser, browser.snapshot.active == tab, let url = browser.engine.pageUrl(tab)
        else { return nil }
        return displayHost(url: url)
    }

    private func show(_ alert: NSAlert) async -> NSApplication.ModalResponse {
        guard let window else { return .abort }
        return await alert.beginSheetModal(for: window)
    }

    private func pageAlert(_ site: String, _ frame: String?, _ message: String, canMute: Bool)
        -> NSAlert
    {
        let alert = NSAlert()
        alert.messageText = switch frame {
        case nil: String(localized: "\(site) says")
        case "": String(localized: "Something embedded in \(site) says")
        case let frame?: String(localized: "\(frame), embedded in \(site), says")
        }
        alert.informativeText = String(message.prefix(2_000))
        alert.showsSuppressionButton = canMute
        alert.suppressionButton?.title = String(localized: "Don’t let this page show more messages")
        return alert
    }

    /// A question that Return never answers with yes: a page may raise it
    /// while the user is typing.
    private func ask(
        _ title: String, _ detail: String, yes: String, destructive: Bool = false,
        on other: NSWindow? = nil
    ) async -> Bool {
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = detail
        let button = alert.addButton(withTitle: yes)
        button.keyEquivalent = ""
        button.hasDestructiveAction = destructive
        alert.addButton(withTitle: String(localized: "Cancel")).keyEquivalent = "\u{1b}"
        guard let other else { return await show(alert) == .alertFirstButtonReturn }
        return await alert.beginSheetModal(for: other) == .alertFirstButtonReturn
    }

    // ---- the app's own questions

    func confirmBurn() async -> Bool {
        await ask(
            String(localized: "Burn browsing data?"),
            String(localized: "This closes all tabs and erases history, cookies and site permissions. Bookmarks stay. It cannot be undone."),
            yes: String(localized: "Burn"), destructive: true
        )
    }

    func confirmShorterHistory() async -> Bool {
        await ask(
            String(localized: "Delete older pages?"),
            String(localized: "Pages older than this will be deleted from your history now."),
            yes: String(localized: "Delete older pages"), destructive: true,
            on: NSApp.keyWindow // the settings window
        )
    }

    /// Returns whether the app was opened.
    func openOtherApp(_ url: URL, private isPrivate: Bool) async -> Bool {
        guard let app = NSWorkspace.shared.urlForApplication(toOpen: url) else {
            browser?.say(String(localized: "No app on this Mac can open that link."))
            return false
        }
        let name = FileManager.default.displayName(atPath: app.path)
        // Who it goes to, without the text a page can put in the link.
        let target = String(url.absoluteString.prefix { $0 != "?" }.prefix(200))
        let ok = await ask(
            String(localized: "Open \(name)?"),
            isPrivate
                ? target + "\n\n" + String(localized: "This leaves private browsing. The app may remember the link.")
                : target,
            yes: String(localized: "Open the App")
        )
        guard ok else { return false }
        return NSWorkspace.shared.open(url)
    }
}

extension PageDialogs: PageHost {
    func alert(tab: UInt64, frame: String?, message: String, canMute: Bool) async -> Bool {
        guard let site = site(tab) else { return false }
        let alert = pageAlert(site, frame, message, canMute: canMute)
        _ = await show(alert)
        return alert.suppressionButton?.state == .on
    }

    func confirm(tab: UInt64, frame: String?, message: String, canMute: Bool) async
        -> (ok: Bool, mute: Bool)
    {
        guard let site = site(tab) else { return (false, false) }
        let alert = pageAlert(site, frame, message, canMute: canMute)
        alert.addButton(withTitle: String(localized: "OK"))
        alert.addButton(withTitle: String(localized: "Cancel"))
        let ok = await show(alert) == .alertFirstButtonReturn
        return (ok, alert.suppressionButton?.state == .on)
    }

    func prompt(tab: UInt64, frame: String?, message: String, initial: String?, canMute: Bool)
        async -> (text: String?, mute: Bool)
    {
        guard let site = site(tab) else { return (nil, false) }
        let alert = pageAlert(site, frame, message, canMute: canMute)
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 260, height: 24))
        field.stringValue = initial ?? ""
        field.setAccessibilityLabel(String(localized: "Answer"))
        alert.accessoryView = field
        alert.window.initialFirstResponder = field
        alert.addButton(withTitle: String(localized: "OK"))
        alert.addButton(withTitle: String(localized: "Cancel"))
        let ok = await show(alert) == .alertFirstButtonReturn
        return (ok ? field.stringValue : nil, alert.suppressionButton?.state == .on)
    }

    func chooseFiles(tab: UInt64, several: Bool, folders: Bool) async -> [URL]? {
        guard browser?.snapshot.active == tab, let window else { return nil }
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = several
        panel.canChooseDirectories = folders
        panel.canChooseFiles = true
        return await panel.beginSheetModal(for: window) == .OK ? panel.urls : nil
    }

    func signIn(tab: UInt64, host: String, secure: Bool) async -> URLCredential? {
        guard browser?.snapshot.active == tab else { return nil }
        let alert = NSAlert()
        alert.messageText = String(localized: "Sign in to \(host)")
        alert.informativeText = secure
            ? "" : String(localized: "This connection is not secure. Others can read your password.")
        let user = NSTextField(frame: NSRect(x: 0, y: 32, width: 260, height: 24))
        user.placeholderString = String(localized: "User name")
        let password = NSSecureTextField(frame: NSRect(x: 0, y: 0, width: 260, height: 24))
        password.placeholderString = String(localized: "Password")
        user.nextKeyView = password
        let fields = NSView(frame: NSRect(x: 0, y: 0, width: 260, height: 56))
        fields.addSubview(user)
        fields.addSubview(password)
        alert.accessoryView = fields
        alert.window.initialFirstResponder = user
        alert.addButton(withTitle: String(localized: "Sign In"))
        alert.addButton(withTitle: String(localized: "Cancel"))
        guard await show(alert) == .alertFirstButtonReturn else { return nil }
        return URLCredential(
            user: user.stringValue, password: password.stringValue, persistence: .none
        )
    }

    /// The core decides whether to allow, refuse or ask (ADR 0015). Only for
    /// the page itself; frames of other origins were refused before.
    func mayCapture(tab: UInt64, kinds: [PermissionKind]) async -> Bool {
        for kind in kinds where await !allows(kind, tab: tab) { return false }
        return !kinds.isEmpty
    }

    private func allows(_ kind: PermissionKind, tab: UInt64) async -> Bool {
        guard let browser, browser.snapshot.active == tab, let core = browser.core, let url = browser.engine.pageUrl(tab),
            let prompt = try? core.permissionPrompt(tab: tab, permission: kind, pageUrl: url)
        else { return false }
        switch prompt {
        case .allow: return true
        case .block: return false
        case .ask(let site):
            guard browser.snapshot.active == tab, let answer = await askSite(site, kind) else {
                return false
            }
            // The page may have changed while the question was open: the core
            // refuses, and stores nothing, if it is no longer on `site`.
            let now = browser.engine.pageUrl(tab) ?? ""
            let granted = try? core.answerPermission(
                tab: tab, permission: kind, pageUrl: now, site: site, answer: answer
            )
            if answer == .allowAlways || answer == .never { browser.saveSettings() }
            return granted ?? false
        }
    }

    private func askSite(_ site: String, _ kind: PermissionKind) async -> PermissionAnswerKind? {
        let alert = NSAlert()
        alert.messageText = Words.asks(kind, site: site)
        alert.addButton(withTitle: String(localized: "Not Now"))
        alert.addButton(withTitle: String(localized: "Allow This Time"))
        alert.addButton(withTitle: String(localized: "Always Allow for This Site"))
        alert.addButton(withTitle: String(localized: "Never for This Site"))
        switch await show(alert).rawValue - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue {
        case 0: return .notNow
        case 1: return .allowOnce
        case 2: return .allowAlways
        case 3: return .never
        default: return nil
        }
    }

    func onDownload(_ download: WKDownload, tab: UInt64) {
        // Only for the page on screen, and one question at a time.
        guard browser?.snapshot.active == tab else { return download.cancel { _ in } }
        download.delegate = self
    }

    func onFullScreen(tab: UInt64, on screen: NSScreen?) {
        guard let site = site(tab), let screen = screen ?? NSScreen.main else { return }
        FullScreenNotice.show(String(localized: "\(site) fills the screen. Press Esc to leave."), on: screen)
    }
}

extension PageDialogs: WKDownloadDelegate {
    func download(
        _ download: WKDownload, decideDestinationUsing response: URLResponse,
        suggestedFilename: String, completionHandler: @escaping @MainActor (URL?) -> Void
    ) {
        guard !askingToSave else { return completionHandler(nil) }
        askingToSave = true
        let name = DownloadName.clean(suggestedFilename)
        let from = response.url.flatMap { displayHost(url: $0.absoluteString) } ?? ""
        Task {
            let ok = await ask(
                String(localized: "Download “\(name)”?"), from,
                yes: String(localized: "Download")
            )
            askingToSave = false
            let folder = FileManager.default.urls(for: .downloadsDirectory, in: .userDomainMask).first
            guard ok, let folder else { return completionHandler(nil) }
            browser?.say(Words.downloading)
            completionHandler(DownloadName.free(name, in: folder))
        }
    }

    func download(
        _ download: WKDownload, willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest,
        decisionHandler: @escaping @MainActor (WKDownload.RedirectPolicy) -> Void
    ) {
        // A secure download stays secure.
        let secure = request.url?.scheme?.lowercased() == "https"
        let was = response.url?.scheme?.lowercased() == "https"
        let strict = browser?.policy.httpsOnly ?? true
        decisionHandler(secure || (!was || !strict) && request.url.map(isHttp) == true ? .allow : .cancel)
    }

    private func isHttp(_ url: URL) -> Bool { url.scheme?.lowercased() == "http" }

    func downloadDidFinish(_ download: WKDownload) {
        browser?.say(Words.downloaded)
    }

    func download(_ download: WKDownload, didFailWithError error: any Error, resumeData: Data?) {
        // Declining the question ends here too.
        guard (error as NSError).code != NSURLErrorCancelled else { return }
        browser?.say(Words.downloadFailed)
    }
}
