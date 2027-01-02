import CoreBindings
import WebKit
import XCTest

@testable import Adapters

/// `pb_ports::conformance`, case by case, on the real Mac adapters.
@MainActor
final class PortConformanceTests: XCTestCase {
    func test_secure_store() throws {
        let store = KeychainStore(service: "pb-conformance")
        try store.delete(name: "k")
        XCTAssertNil(try store.get(name: "k"))
        try store.put(name: "k", value: Data("one".utf8))
        XCTAssertEqual(try store.get(name: "k"), Data("one".utf8))
        try store.put(name: "k", value: Data("two".utf8))
        // Values survive a restart: another instance reads the same store.
        XCTAssertEqual(try KeychainStore(service: "pb-conformance").get(name: "k"), Data("two".utf8))
        try store.delete(name: "k")
        XCTAssertNil(try store.get(name: "k"))
        try store.delete(name: "k")
    }

    func test_platform() throws {
        let folder = try temporaryFolder()
        let platform = MacPlatform(folder: folder)
        let draws = try (0..<64).map { _ in try platform.randomBytes(len: 24) }
        XCTAssertEqual(Set(draws).count, 64)
        XCTAssertFalse(draws.contains(Data(count: 24)))
        XCTAssertEqual(try platform.randomBytes(len: 13).count, 13)
        XCTAssertEqual(try platform.randomBytes(len: 0).count, 0)
        let first = platform.nowUnixMs()
        XCTAssertGreaterThanOrEqual(platform.nowUnixMs(), first)
        XCTAssertEqual(platform.dataDir(), folder.path)
    }

    func test_shields_target() async throws {
        let blocker = ContentBlocker(folder: try temporaryFolder())
        XCTAssertEqual(blocker.acceptedFormats(), [.webKitContentRules])
        let good = Data(#"[{"trigger":{"url-filter":"ads"},"action":{"type":"block"}}]"#.utf8)
        try blocker.apply(format: .webKitContentRules, rules: good)
        let applied = await blocker.settled()
        XCTAssertTrue(applied)
        XCTAssertThrowsError(try blocker.apply(format: .geckoExtension, rules: Data())) {
            XCTAssertEqual($0 as? AdapterError, .Unsupported)
        }
        XCTAssertTrue(blocker.isActive)
        // Rules WebKit refuses leave the old ones in force.
        try blocker.apply(format: .webKitContentRules, rules: Data("not rules".utf8))
        let refused = await blocker.settled()
        XCTAssertFalse(refused)
        XCTAssertTrue(blocker.failed)
        XCTAssertTrue(blocker.isActive)
    }

    func test_compiled_rules_are_found_again_only_as_a_whole() async throws {
        let folder = try temporaryFolder()
        let first = ContentBlocker(folder: folder)
        let list = #"[{"trigger":{"url-filter":"ads"},"action":{"type":"block"}}]"#
        try first.apply(format: .webKitContentRules, rules: Data("\(list)\n\(list)".utf8))
        _ = await first.settled()
        let whole = await ContentBlocker(folder: folder).restore()
        XCTAssertTrue(whole)

        let store = try XCTUnwrap(WKContentRuleListStore(url: folder))
        let names = await store.availableIdentifiers() ?? []
        let one = try XCTUnwrap(names.first { $0.hasPrefix(RuleSet.prefix) })
        try await store.removeContentRuleList(forIdentifier: one)
        let part = await ContentBlocker(folder: folder).restore()
        XCTAssertFalse(part)
    }

    func test_engine() throws {
        let engine = WebKitEngine(blocker: ContentBlocker(folder: try temporaryFolder()))
        engine.releaseLoads()
        XCTAssertEqual(engine.capabilities(), engine.capabilities())

        try engine.openTab(id: 1, private: false)
        let view = engine.view(1)
        try engine.openTab(id: 1, private: false)
        XCTAssertTrue(engine.view(1) === view)
        try engine.loadUrl(id: 1, url: "about:blank")
        try engine.closeTab(id: 1)
        let calls: [() throws -> Void] = [
            { try engine.closeTab(id: 1) },
            { try engine.loadUrl(id: 1, url: "about:blank") },
            { try engine.goBack(id: 1) },
            { try engine.goForward(id: 1) },
            { try engine.reload(id: 1) },
            { try engine.stop(id: 1) },
            { try engine.find(id: 1, request: .next) },
            { try engine.setZoom(id: 1, percent: 125) },
            { try engine.setMuted(id: 1, muted: true) },
            { try engine.setDesktopMode(id: 1, desktop: true) },
        ]
        for call in calls {
            XCTAssertThrowsError(try call()) {
                XCTAssertEqual($0 as? AdapterError, .UnknownTab(id: 1))
            }
        }

        try engine.openTab(id: 3, private: false)
        try engine.goBack(id: 3)
        try engine.goForward(id: 3)
        try engine.stop(id: 3)
        for step in [FindRequestInfo.next, .previous, .stop, .start(query: "x"), .next, .stop] {
            try engine.find(id: 3, request: step)
        }
        try engine.reload(id: 3)
        try engine.setZoom(id: 3, percent: 150)
        XCTAssertEqual(engine.view(3)?.pageZoom, 1.5)
        try engine.setDesktopMode(id: 3, desktop: true)
        XCTAssertThrowsError(try engine.setMuted(id: 3, muted: true)) {
            XCTAssertEqual($0 as? AdapterError, .Unsupported)
        }
        try engine.closeTab(id: 3)

        try engine.applyPrivacy(settings: EnginePrivacyInfo(
            blockThirdPartyCookies: true, sendGpc: true, httpsOnly: true
        ))
        try engine.openTab(id: 2, private: true)
        XCTAssertEqual(engine.view(2)?.configuration.websiteDataStore.isPersistent, false)
        try engine.closeTab(id: 2)
    }
}
