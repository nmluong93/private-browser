import AppKit
import CoreBindings
import CryptoKit
import SwiftUI
import WebKit
import XCTest

@testable import Adapters
@testable import PrivateBrowser

/// The critical flows on the real core and the real WebKit.
@MainActor
final class BrowsingTests: XCTestCase {
    private var site: LocalSite!
    private var browser: Browser!
    private var folder: URL!
    private var lists: URL!
    private let keychain = "pb-test-\(UUID().uuidString)"

    override func setUp() async throws {
        folder = try temporaryFolder()
        lists = try temporaryFolder()
        try "/ads.js\n##.sponsored\n".write(
            to: lists.appendingPathComponent("test.txt"), atomically: true, encoding: .utf8
        )
        site = try await LocalSite([
            "/": .html("""
                <title>Home</title><h1>Home</h1><p class="sponsored">Buy</p>
                <a id="next" href="/next">next</a><script src="/ads.js"></script>
                """),
            "/next": .html("<title>Next</title>Second page, second visit"),
            "/ads.js": .init(headers: ["Content-Type": "text/javascript"], body: "window.ad = 1"),
            "/slow": .init(hangs: true),
        ])
        browser = try await makeBrowser()
    }

    override func tearDown() async throws {
        site.stop()
        for name in ["master", "data", "key"] {
            try? KeychainStore(service: keychain).delete(name: name)
        }
        browser = nil
    }

    private func makeBrowser() async throws -> Browser {
        // As tools/lists/dangerous.py writes it.
        let sites = lists.appendingPathComponent("sites.bin")
        let name = SHA256.hash(data: Data("dangerous-site.test".utf8)).prefix(8)
        try (Data("PBSITES1".utf8) + Data(name)).write(to: sites)
        let b = Browser(
            folder: folder, lists: lists, dangerousSites: sites, keychain: keychain,
            blocker: ContentBlocker(folder: try temporaryFolder())
        )
        await b.start()
        XCTAssertFalse(b.startFailed)
        try await until("the blocker is ready") { !b.shieldsUpdating }
        XCTAssertFalse(b.shieldsFailed)
        XCTAssertFalse(b.warningsFailed)
        return b
    }

    private func until(
        _ what: String, seconds: Double = 20, line: UInt = #line, _ done: () async -> Bool
    ) async throws {
        let end = Date().addingTimeInterval(seconds)
        while await !done() {
            guard Date() < end else {
                XCTFail("waited too long until \(what)", line: line)
                throw CancellationError()
            }
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    private func js(_ script: String) async throws -> Any? {
        let id = try XCTUnwrap(browser.snapshot.active)
        return try await browser.engine.view(id)?.evaluateJavaScript(script)
    }

    /// Open the site the way a user does: HTTPS fails, plain HTTP is chosen.
    private func openSite(_ path: String = "/", title: String = "Home") async throws {
        browser.submit(site.address + path)
        try await until("the choice shows") { self.browser.active?.loadError == .httpsUnavailable }
        browser.continueOverHttp(try XCTUnwrap(browser.snapshot.active))
        try await until("the page shows") {
            self.browser.active?.title == title && self.browser.active?.loading == false
        }
    }

    func test_plain_http_opens_only_after_the_user_agrees() async throws {
        browser.submit(site.address + "/")
        try await until("the choice shows") { self.browser.active?.loadError == .httpsUnavailable }
        XCTAssertEqual(site.requests, [])
        XCTAssertEqual(
            browser.core?.errorPage(tab: browser.snapshot.active!)?.secondary, .continueOverHttp
        )
        browser.continueOverHttp(browser.snapshot.active!)
        try await until("the page shows") { self.browser.active?.title == "Home" }
        XCTAssertEqual(browser.active?.url, site.address + "/")
        XCTAssertNil(browser.active?.loadError)
    }

    func test_ads_are_blocked_and_hidden_until_shields_are_off() async throws {
        try await openSite()
        XCTAssertFalse(site.requests.contains("/ads.js"))
        let hidden = "getComputedStyle(document.querySelector('.sponsored')).display"
        let shown = try await js(hidden) as? String
        XCTAssertEqual(shown, "none")

        await browser.setShields(browser.snapshot.active!, enabled: false)
        try await until("the ad loads") { self.site.requests.contains("/ads.js") }
        XCTAssertEqual(browser.shields(browser.snapshot.active!)?.enabled, false)
    }

    func test_pages_see_global_privacy_control() async throws {
        try await openSite()
        let on = try await js("navigator.globalPrivacyControl") as? Bool
        XCTAssertEqual(on, true)
    }

    func test_back_and_forward() async throws {
        try await openSite()
        _ = try await js("document.getElementById('next').click()")
        try await until("the next page shows") { self.browser.active?.title == "Next" }
        XCTAssertEqual(browser.active?.url, site.address + "/next")
        XCTAssertEqual(browser.active?.canGoBack, true)
        browser.dispatch(.goBack(tab: browser.snapshot.active!))
        try await until("the first page is back") {
            self.browser.active?.url == self.site.address + "/"
                && self.browser.active?.canGoForward == true
        }
    }

    func test_a_page_never_stands_under_an_address_that_is_only_loading() async throws {
        try await openSite()
        _ = try await js("location.href = '/slow'; 1")
        try await until("the load hangs") { self.site.requests.contains("/slow") }
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(browser.active?.url, site.address + "/")
        XCTAssertEqual(browser.engine.pageUrl(browser.snapshot.active!), site.address + "/")
        browser.dispatch(.stop(tab: browser.snapshot.active!))
        try await until("the load ends") { self.browser.active?.loading == false }
        XCTAssertEqual(browser.active?.url, site.address + "/")
    }

    func test_regression_a_stopped_load_leaves_no_address_over_the_old_page() async throws {
        try await openSite()
        let tab = browser.snapshot.active!
        browser.submit(site.address + "/slow")
        try await until("the load hangs") { self.site.requests.contains("/slow") }
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(browser.engine.pageUrl(tab), site.address + "/")
        browser.dispatch(.stop(tab: tab))
        try await until("the load ends") { self.browser.active?.loading == false }
        XCTAssertEqual(browser.engine.pageUrl(tab), site.address + "/")
    }

    func test_regression_a_load_within_the_page_ends() async throws {
        try await openSite()
        browser.submit(site.address + "/#next")
        try await until("the address follows") {
            self.browser.active?.url == self.site.address + "/#next"
                && self.browser.active?.loading == false
        }
        _ = try await js("document.getElementById('next').click()")
        try await until("later loads still end") {
            self.browser.active?.title == "Next" && self.browser.active?.loading == false
        }
    }

    func test_back_within_a_page_shows_the_earlier_address() async throws {
        try await openSite()
        _ = try await js("history.pushState({}, '', '/app/1'); 1")
        try await until("the address follows") {
            self.browser.active?.url == self.site.address + "/app/1"
        }
        browser.dispatch(.goBack(tab: browser.snapshot.active!))
        try await until("the first address is back") {
            self.browser.active?.url == self.site.address + "/"
        }
    }

    func test_regression_a_site_password_is_forgotten_by_a_burn() async throws {
        let engine = browser.engine
        browser.newTab(private: false)
        let tab = browser.snapshot.active!
        let space = URLProtectionSpace(
            host: "a.example", port: 443, protocol: "https", realm: "r",
            authenticationMethod: NSURLAuthenticationMethodHTTPBasic
        )
        let answer = URLCredential(user: "u", password: "p", persistence: .none)
        engine.remember(answer, for: space, tab: tab, isPrivate: false)
        XCTAssertNotNil(engine.signIn(for: space, isPrivate: false))
        XCTAssertNil(engine.signIn(for: space, isPrivate: true))
        await browser.burn()
        XCTAssertNil(engine.signIn(for: space, isPrivate: false))
        // Answered after the tab went.
        engine.remember(answer, for: space, tab: tab, isPrivate: false)
        XCTAssertNil(engine.signIn(for: space, isPrivate: false))
    }

    func test_regression_a_focused_address_bar_follows_the_page() async throws {
        _ = NSApplication.shared
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 800, height: 60), styleMask: [.titled],
            backing: .buffered, defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(
            rootView: ToolbarRow(address: AddressModel()).environment(browser)
        )
        window.orderFront(nil)
        defer { window.close() }
        func field(in view: NSView?) -> AddressField.Field? {
            view as? AddressField.Field
                ?? view?.subviews.lazy.compactMap { field(in: $0) }.first
        }
        try await until("the field is there") { field(in: window.contentView) != nil }
        let bar = try XCTUnwrap(field(in: window.contentView))
        window.makeFirstResponder(bar)
        XCTAssertNotNil(bar.currentEditor())

        try await openSite()
        try await until("it names the site") { bar.stringValue.contains("127.0.0.1") }
        // Typed text stays, but not over another tab's page.
        window.makeFirstResponder(bar)
        bar.currentEditor()?.string = "half typed"
        _ = try await js("history.pushState({}, '', '/app/1'); 1")
        try await until("the page moves") {
            self.browser.active?.url == self.site.address + "/app/1"
        }
        XCTAssertEqual(bar.stringValue, "half typed")
        browser.dispatch(.openTab(url: nil, private: false))
        try await until("it lets go") { bar.stringValue == "" }
    }

    func test_a_dangerous_site_is_refused_until_the_user_insists() async throws {
        try await openSite()
        let tab = browser.snapshot.active!
        _ = try await js("location.href = 'https://login.dangerous-site.test/'; 1")
        try await until("the warning shows") { self.browser.active?.loadError == .dangerousSite }
        let page = try XCTUnwrap(browser.core?.errorPage(tab: tab))
        XCTAssertEqual(page.primary, .returnToPage)
        XCTAssertEqual(page.secondary, .openDangerousSite)

        browser.dispatch(.stop(tab: tab))
        try await until("the page is back") { self.browser.active?.loadError == nil }
        XCTAssertEqual(browser.active?.url, site.address + "/")
        let title = try await js("document.title") as? String
        XCTAssertEqual(title, "Home")

        browser.submit("https://dangerous-site.test/")
        try await until("it warns again") { self.browser.active?.loadError == .dangerousSite }
        browser.openDangerousSite(tab)
        // The name never exists, so trying to open it fails another way.
        try await until("it was tried") {
            self.browser.active?.loadError.map { $0 != .dangerousSite } ?? false
        }
    }

    func test_a_page_can_change_its_own_address() async throws {
        try await openSite()
        _ = try await js("history.pushState({}, '', '/app/1'); 1")
        try await until("the address follows") {
            self.browser.active?.url == self.site.address + "/app/1"
        }
    }

    func test_going_back_from_an_error_shows_the_page_again() async throws {
        try await openSite()
        browser.submit("https://127.0.0.1:1/")
        try await until("the error shows") { self.browser.active?.loadError != nil }
        XCTAssertEqual(browser.active?.canGoBack, true)
        browser.dispatch(.goBack(tab: browser.snapshot.active!))
        try await until("the page is back") {
            self.browser.active?.loadError == nil && self.browser.active?.loading == false
        }
        XCTAssertEqual(browser.active?.url, site.address + "/")
    }

    func test_a_new_window_opens_as_a_tab_of_the_same_kind() async throws {
        browser.newTab(private: true)
        try await openSite()
        _ = try await js("const a = document.createElement('a'); a.href = '/next'; a.target = '_blank'; document.body.append(a); a.click(); 1")
        try await until("the tab opens") { self.browser.snapshot.tabs.count == 2 }
        XCTAssertTrue(browser.snapshot.tabs.allSatisfy(\.private))
    }

    func test_find_reports_whether_there_is_a_match() async throws {
        try await openSite("/next", title: "Next")
        let tab = browser.snapshot.active!
        browser.dispatch(.findInPage(tab: tab, query: "second"))
        try await until("it is found") { self.browser.active?.find?.total == 1 }
        browser.dispatch(.findInPage(tab: tab, query: "zebra"))
        try await until("it is not") { self.browser.active?.find?.total == 0 }
    }

    func test_history_keeps_normal_pages_only_and_burn_erases_it() async throws {
        browser.newTab(private: true)
        try await openSite()
        browser.dispatch(.closeAllPrivateTabs)
        var kept = await browser.withData { try $0.history(limit: 10, offset: 0) }
        XCTAssertEqual(kept, [])

        browser.newTab(private: false)
        try await openSite()
        try await until("the visit is kept") {
            await self.browser.withData { try $0.history(limit: 10, offset: 0).count } == 1
        }
        _ = try await js("document.cookie = 'a=1; max-age=3600'; 1")
        await browser.burn()
        XCTAssertEqual(browser.snapshot.tabs, [])
        kept = await browser.withData { try $0.history(limit: 10, offset: 0) }
        XCTAssertEqual(kept, [])
        XCTAssertEqual(browser.notice?.text, Words.burnDone)
        let cookies = await WKWebsiteDataStore.default().httpCookieStore.allCookies()
        XCTAssertEqual(cookies.count, 0)
    }

    func test_tabs_come_back_after_a_restart_but_private_ones_do_not() async throws {
        try await openSite()
        browser.newTab(private: true)
        browser.submit("https://127.0.0.1:1/secret")
        await browser.onExit()
        let files = try FileManager.default.contentsOfDirectory(
            at: folder, includingPropertiesForKeys: nil
        )
        for file in files {
            let bytes = try Data(contentsOf: file)
            XCTAssertNil(bytes.range(of: Data("127.0.0.1".utf8)), file.lastPathComponent)
        }

        browser = try await makeBrowser()
        XCTAssertEqual(browser.snapshot.tabs.count, 1)
        XCTAssertEqual(browser.snapshot.tabs.first?.private, false)
        // Opening without HTTPS was a choice for that visit only.
        let secure = site.address.replacingOccurrences(of: "http:", with: "https:")
        XCTAssertEqual(browser.snapshot.tabs.first?.url, secure + "/")
    }

    func test_only_the_page_on_screen_may_ask_for_the_camera() async throws {
        // No window, so nobody can agree: every path must refuse.
        try await openSite()
        let first = browser.snapshot.active!
        let shown = await browser.dialogs.mayCapture(tab: first, kinds: [.camera])
        XCTAssertFalse(shown)
        browser.newTab(private: false)
        let hidden = await browser.dialogs.mayCapture(tab: first, kinds: [.camera])
        XCTAssertFalse(hidden)
        let none = await browser.dialogs.mayCapture(tab: first, kinds: [])
        XCTAssertFalse(none)
    }
}

/// The lists the app ships, on the real WebKit compiler.
@MainActor
final class ShippedListsTests: XCTestCase {
    func test_webkit_accepts_every_shipped_list_at_once() async throws {
        let path = try XCTUnwrap(
            ProcessInfo.processInfo.environment["PB_FILTER_LISTS"],
            "set PB_FILTER_LISTS to the folder scripts/fetch-filter-lists.sh wrote"
        )
        let blocker = ContentBlocker(folder: try temporaryFolder())
        let engine = WebKitEngine(blocker: blocker)
        let core = try BrowserCore(engine: engine, shields: blocker, policy: defaultPolicy())
        let start = Date()
        let rules = try core.compileRules(
            lists: FilterLists(folder: URL(fileURLWithPath: path)).load(cookieBanners: true)
        )
        let compiled = Date()
        try core.installRules(rules: rules)
        let ok = await blocker.settled()
        XCTAssertTrue(ok)
        print("lists: core \(compiled.timeIntervalSince(start)) s, WebKit \(Date().timeIntervalSince(compiled)) s")
    }
}
