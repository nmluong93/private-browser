import CoreBindings
import CryptoKit
import Foundation
import WebKit

/// `ShieldsTarget` on WebKit's content-rule lists. WebKit compiles the
/// core's rules in the background and blocks in its own network process.
/// The old rules stay until the new ones work.
public final class ContentBlocker: ShieldsAdapter, @unchecked Sendable {
    private static let upgradeName = "upgrade-1"
    /// Everything a secure page loads is secure too (HTTPS-only).
    private static let upgradeRules = """
        [{"trigger":{"url-filter":"^http://","if-top-url":["^https://"]},\
        "action":{"type":"make-https"}}]
        """

    private let store: WKContentRuleListStore?
    @MainActor private var rules: [WKContentRuleList] = []
    @MainActor private var upgrade: WKContentRuleList?
    @MainActor private var upgrades = true
    @MainActor private var pages = NSHashTable<WKUserContentController>.weakObjects()
    @MainActor private var latest = 0
    @MainActor private var pending: Task<Bool, Never>?

    /// Whether the last rules the core sent are in force.
    @MainActor public private(set) var failed = false
    @MainActor public var isActive: Bool { !rules.isEmpty }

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
        if rules.isEmpty {
            let names = await store.availableIdentifiers() ?? []
            // Only a complete set: a crash may have left a part of one.
            for set in Set(names.compactMap(RuleSet.init(name:))) {
                if let found = await stored(set), rules.isEmpty { rules = found }
            }
        }
        refreshPages()
        return isActive
    }

    /// Wait until the rules sent last are in force. Returns whether they are.
    @MainActor
    public func settled() async -> Bool {
        while let task = pending {
            let turn = latest
            let ok = await task.value
            if turn == latest { return ok }
        }
        return isActive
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
        // The core sends one list per line; WebKit limits the size of each.
        let (set, texts) = await Task.detached(priority: .userInitiated) {
            let texts = data.split(separator: UInt8(ascii: "\n"))
                .filter { $0.count > 2 } // not "[]"
                .map { String(decoding: $0, as: UTF8.self) }
            let digest = SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
            return (RuleSet(digest: digest, count: texts.count), texts)
        }.value
        guard turn == latest else { return false }
        var lists = await stored(set)
        if lists == nil {
            lists = []
            for (name, text) in zip(set.names, texts) {
                guard turn == latest else { return false }
                let list = try? await store.compileContentRuleList(
                    forIdentifier: name, encodedContentRuleList: text
                )
                guard let list else {
                    lists = nil
                    break
                }
                lists?.append(list)
            }
        }
        guard turn == latest else { return false }
        failed = lists == nil
        guard let lists else { return false }
        rules = lists
        refreshPages()
        // Old rules name the sites where shields were off.
        for old in await store.availableIdentifiers() ?? []
        where old.hasPrefix(RuleSet.prefix) && !set.names.contains(old) && turn == latest {
            try? await store.removeContentRuleList(forIdentifier: old)
        }
        return true
    }

    /// The compiled lists of `set`, or nil unless all are on disk.
    @MainActor
    private func stored(_ set: RuleSet) async -> [WKContentRuleList]? {
        guard let store else { return nil }
        var found: [WKContentRuleList] = []
        for name in set.names {
            guard let list = try? await store.contentRuleList(forIdentifier: name) else { return nil }
            found.append(list)
        }
        return found
    }

    @MainActor
    private func refreshPages() {
        pages.allObjects.forEach(attach)
    }

    @MainActor
    private func attach(to controller: WKUserContentController) {
        controller.removeAllContentRuleLists()
        rules.forEach(controller.add)
        if upgrades, let upgrade { controller.add(upgrade) }
    }
}

/// The names on disk of the lists that belong together.
struct RuleSet: Hashable, Sendable {
    static let prefix = "shields-"
    let digest: String
    let count: Int

    init(digest: String, count: Int) {
        self.digest = digest
        self.count = count
    }

    init?(name: String) {
        let parts = name.split(separator: "-")
        guard name.hasPrefix(Self.prefix), parts.count == 4, let count = Int(parts[2]) else {
            return nil
        }
        self.init(digest: String(parts[1]), count: count)
    }

    var names: [String] { (0..<count).map { "\(Self.prefix)\(digest)-\(count)-\($0)" } }
}
