import CoreBindings
import XCTest

@testable import Adapters
@testable import PrivateBrowser

final class RulesTests: XCTestCase {
    private func sort(
        _ url: String, fromCore: Bool = false, redirect: Bool = false, gesture: Bool = false,
        httpsOnly: Bool = true, allowed: String? = nil
    ) -> MainLoad {
        sortMainLoad(
            url: URL(string: url)!, fromCore: fromCore, redirect: redirect, userGesture: gesture,
            httpsOnly: httpsOnly, httpAllowedHost: allowed
        )
    }

    func test_regression_a_page_cannot_download_over_plain_http() {
        func may(_ url: String, strict: Bool = true, allowed: String? = nil) -> Bool {
            mayDownload(URL(string: url)!, httpsOnly: strict, httpAllowedHost: allowed)
        }
        XCTAssertFalse(may("http://a.example/file"))
        XCTAssertFalse(may("file:///etc/hosts"))
        XCTAssertTrue(may("https://a.example/file"))
        XCTAssertTrue(may("data:text/plain,hi"))
        XCTAssertTrue(may("blob:https://a.example/1"))
        XCTAssertTrue(may("http://a.example/file", allowed: "a.example"))
        XCTAssertTrue(may("http://a.example/file", strict: false))
    }

    func test_only_a_hash_part_of_the_same_page_is_the_same_document() {
        let page = URL(string: "https://a.example/x?q=1#top")!
        XCTAssertTrue(isSameDocument(URL(string: "https://a.example/x?q=1#end")!, page))
        XCTAssertFalse(isSameDocument(URL(string: "https://a.example/x?q=1")!, page))
        XCTAssertFalse(isSameDocument(URL(string: "https://a.example/x#end")!, page))
        XCTAssertFalse(isSameDocument(URL(string: "https://b.example/x?q=1#end")!, page))
    }

    func test_regression_website_data_stays_out_of_backups() throws {
        let folder = try temporaryFolder().appendingPathComponent("WebKit")
        Storage.keepOutOfBackups(folder)
        // A new URL: resource values are cached per URL.
        let values = try URL(fileURLWithPath: folder.path)
            .resourceValues(forKeys: [.isExcludedFromBackupKey])
        XCTAssertEqual(values.isExcludedFromBackup, true)
    }

    func test_regression_only_the_pages_own_origin_may_ask_for_devices() {
        let page = URL(string: "https://a.example/call")!
        func own(_ scheme: String, _ host: String, _ port: Int, _ page: URL) -> Bool {
            isOrigin(scheme: scheme, host: host, port: port, of: page)
        }
        XCTAssertTrue(own("https", "a.example", 0, page))
        XCTAssertTrue(own("https", "a.example", 443, page))
        XCTAssertFalse(own("https", "frame.example", 0, page))
        XCTAssertFalse(own("https", "sub.a.example", 0, page))
        XCTAssertFalse(own("http", "a.example", 0, page))
        XCTAssertFalse(own("https", "a.example", 8443, page))
        XCTAssertFalse(own("", "", 0, page))
        XCTAssertTrue(own("https", "a.example", 8443, URL(string: "https://a.example:8443/")!))
        XCTAssertFalse(own("https", "a.example", 0, URL(string: "https://a.example:8443/")!))
    }

    func test_secure_pages_load() {
        XCTAssertEqual(sort("https://a.example/"), .proceed)
        XCTAssertEqual(sort("HTTPS://a.example/"), .proceed)
        XCTAssertEqual(sort("about:blank"), .proceed)
    }

    func test_plain_http_from_a_page_goes_through_the_core() {
        XCTAssertEqual(sort("http://a.example/"), .askCore)
        XCTAssertEqual(sort("http://a.example/", redirect: true), .httpsUnavailable)
        XCTAssertEqual(sort("http://a.example/", fromCore: true), .proceed)
        XCTAssertEqual(sort("http://a.example/", httpsOnly: false), .proceed)
    }

    func test_plain_http_stays_on_the_host_the_user_chose() {
        XCTAssertEqual(sort("http://a.example/x", allowed: "a.example"), .proceed)
        XCTAssertEqual(sort("http://b.example/x", allowed: "a.example"), .askCore)
    }

    func test_other_apps_open_only_on_a_click() {
        XCTAssertEqual(sort("mailto:x@a.example", gesture: true), .externalApp)
        XCTAssertEqual(sort("mailto:x@a.example"), .refuse)
    }

    func test_anything_else_is_refused() {
        for url in ["file:///etc/passwd", "javascript:alert(1)", "data:text/html,x", "about:srcdoc", "x-apple:1"] {
            XCTAssertEqual(sort(url, gesture: true), .refuse, url)
        }
    }

    func test_origin_is_scheme_host_and_port() {
        let a = URL(string: "https://a.example/1")!
        XCTAssertTrue(sameOrigin(a, URL(string: "https://A.example/2#x")!))
        for other in ["http://a.example/1", "https://b.example/1", "https://a.example:8443/1"] {
            XCTAssertFalse(sameOrigin(a, URL(string: other)!), other)
        }
    }

    func test_secure_address_keeps_the_rest() {
        XCTAssertEqual(
            secureAddress(URL(string: "http://a.example:81/x?u=http://b/#y")!),
            "https://a.example:81/x?u=http://b/#y"
        )
    }

    func test_load_errors_become_codes() {
        let kind = { loadErrorKind(NSError(domain: NSURLErrorDomain, code: $0)) }
        XCTAssertEqual(kind(NSURLErrorNotConnectedToInternet), .offline)
        XCTAssertEqual(kind(NSURLErrorCannotFindHost), .hostNotFound)
        XCTAssertEqual(kind(NSURLErrorCannotConnectToHost), .connectionFailed)
        XCTAssertEqual(kind(NSURLErrorTimedOut), .timedOut)
        XCTAssertEqual(kind(NSURLErrorServerCertificateUntrusted), .insecureConnection)
        XCTAssertEqual(loadErrorKind(NSError(domain: "other", code: -1001)), .other)
    }

    func test_download_names_cannot_leave_the_folder() {
        XCTAssertEqual(DownloadName.clean("../../.zshrc"), "zshrc")
        XCTAssertEqual(DownloadName.clean("a\\b\\report 1.pdf"), "report 1.pdf")
        XCTAssertEqual(DownloadName.clean("..."), "download")
        XCTAssertEqual(DownloadName.clean("x\u{202E}gpj.exe"), "xgpj.exe")
        XCTAssertTrue(DownloadName.clean(String(repeating: "a", count: 500) + ".pdf").hasSuffix(".pdf"))
        XCTAssertLessThanOrEqual(DownloadName.clean(String(repeating: "a", count: 500)).count, 120)
    }

    func test_a_download_never_replaces_a_file() throws {
        let folder = try temporaryFolder()
        let first = DownloadName.free("a.txt", in: folder)
        try Data().write(to: first)
        XCTAssertEqual(DownloadName.free("a.txt", in: folder).lastPathComponent, "a 2.txt")
    }

    func test_the_user_agent_is_safaris() {
        let v = { safariName(system: OperatingSystemVersion(majorVersion: $0, minorVersion: 1, patchVersion: 0)) }
        XCTAssertEqual(v(14), "Version/17.6 Safari/605.1.15")
        XCTAssertEqual(v(15), "Version/18.6 Safari/605.1.15")
        XCTAssertEqual(v(26), "Version/26.0 Safari/605.1.15")
    }
}

extension XCTestCase {
    func temporaryFolder() throws -> URL {
        let folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("pb-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: folder) }
        return folder
    }
}
