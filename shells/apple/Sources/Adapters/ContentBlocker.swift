import CoreBindings
import CryptoKit
import Foundation
import WebKit

/// `ShieldsTarget` on WebKit's content-rule lists. WebKit compiles the
/// core's rules in the background and blocks in its own network process.
/// The old rules stay until the new ones work.
public final class ContentBlocker: ShieldsAdapter, @unchecked Sendable {
    private static let prefix = "shields-"
    private static let upgradeName = "upgrade-1"
    /// Everything a secure page loads is secure too (HTTPS-only).
    private static let upgradeRules = """
        [{"trigger":{"url-filter":"^http://","if-top-url":["^https://"]},\
        "action":{"type":"make-https"}}]
        """

    private let store: WKContentRuleListStore?
    @MainActor private var rules: WKContentRuleList?
    @MainActor private var upgrade: WKContentRuleList?
    @MainActor private var upgrades = true
    @MainActor private var pages = NSHashTable<WKUserContentController>.weakObjects()
    @MainActor private var latest = 0
    @MainActor private var pending: Task<Bool, Never>?

    /// Whether the last rules the core sent are in force.
    @MainActor public private(set) var failed = false
    @MainActor public var isActive: Bool { rules != nil }

    public init(folder: URL? = nil) {
        store = folder.map { WKContentRuleListStore(url: $0) } ?? WKContentRuleListStore.default()
    }

    // ---- the port

    public func acceptedFormats() -> [RuleFormatKind] { [.webKitContentRules] }

    public func apply(format: RuleFormatKind, rules: Data) throws {
        guard format == .webKitContentRules else { throw AdapterError.Unsupported }
        try MainActor.assumeIsolated {
            guard store != nil else { throw AdapterError.Platform(reason: "no rule store") }
            latest += 1
            let mine = latest
            pending = Task { await self.install(rules, turn: mine) }
        }
    }

    // ---- the app

    /// Use the rules compiled on an earlier run, so that the first page is
    /// protected without waiting for the lists. Returns whether there were
    /// any.
    @MainActor
    public func restore() async -> Bool {
        guard let store else { return false }
        upgrade = try? await store.compileContentRuleList(
            forIdentifier: Self.upgradeName, encodedContentRuleList: Self.upgradeRules
        )
        if rules == nil {
            for name in await store.availableIdentifiers() ?? []
            where name.hasPrefix(Self.prefix) {
                let found = try? await store.contentRuleList(forIdentifier: name)
                if rules == nil, let found { rules = found }
            }
        }
        refreshPages()
        return rules != nil
    }

    /// Wait until the rules sent last are in force. Returns whether they are.
    @MainActor
    public func settled() async -> Bool {
        while let task = pending {
            let turn = latest
            let ok = await task.value
            if turn == latest { return ok }
        }
        return rules != nil
    }

    /// Block in the pages of `controller` from now on.
    @MainActor
    func protect(_ controller: WKUserContentController) {
        pages.add(controller)
        attach(to: controller)
    }

    @MainActor
    func setUpgrades(_ on: Bool) {
        guard on != upgrades else { return }
        upgrades = on
        refreshPages()
    }

    @MainActor
    private func install(_ data: Data, turn: Int) async -> Bool {
        guard let store else { return false }
        let (name, text) = await Task.detached(priority: .userInitiated) {
            let digest = SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
            return (Self.prefix + digest, String(decoding: data, as: UTF8.self))
        }.value
        guard turn == latest else { return false }
        var list = try? await store.contentRuleList(forIdentifier: name)
        if list == nil {
            guard turn == latest else { return false }
            list = try? await store.compileContentRuleList(
                forIdentifier: name, encodedContentRuleList: text
            )
        }
        guard turn == latest else { return false }
        failed = list == nil
        guard let list else { return false }
        rules = list
        refreshPages()
        // Old rules name the sites where shields were off.
        for old in await store.availableIdentifiers() ?? []
        where old.hasPrefix(Self.prefix) && old != name && turn == latest {
            try? await store.removeContentRuleList(forIdentifier: old)
        }
        return true
    }

    @MainActor
    private func refreshPages() {
        pages.allObjects.forEach(attach)
    }

    @MainActor
    private func attach(to controller: WKUserContentController) {
        controller.removeAllContentRuleLists()
        if let rules { controller.add(rules) }
        if upgrades, let upgrade { controller.add(upgrade) }
    }
}
