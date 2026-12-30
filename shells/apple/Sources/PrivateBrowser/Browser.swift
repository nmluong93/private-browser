import Adapters
import AppKit
import CoreBindings
import Observation
import WebKit

/// A short message for the user.
struct Notice: Equatable {
    let text: String
    let id = UUID()
}

/// Which side panel is open.
enum Panel { case history, bookmarks }

/// Connects the core to WebKit, the encrypted files and the window. It holds
/// no browser state of its own: views draw `snapshot` and send commands.
@MainActor
@Observable
final class Browser {
    static let suggestions: UInt32 = 8

    @ObservationIgnored let engine: WebKitEngine
    @ObservationIgnored let dialogs = PageDialogs()
    @ObservationIgnored private let blocker: ContentBlocker
    @ObservationIgnored private let platform: MacPlatform
    @ObservationIgnored private let storage: Storage
    @ObservationIgnored private let lists: FilterLists
    @ObservationIgnored private let dangerousSites: URL

    /// Nil until the core has started.
    private(set) var core: BrowserCore?
    private(set) var snapshot = BrowserSnapshot(tabs: [], active: nil, canReopenClosedTab: false)
    var notice: Notice?
    var panel: Panel?
    private(set) var startFailed = false
    /// Ad blocking could not start; the shield says so.
    private(set) var shieldsFailed = false
    /// Dangerous sites open without a warning; the shield says so.
    private(set) var warningsFailed = false
    /// New blocking rules are on their way.
    private(set) var shieldsUpdating = false
    /// Changes when settings, bookmarks or per-site choices do.
    private(set) var revision = 0
    /// Changes when the address bar should take the keyboard.
    private(set) var focusAddress = 0
    /// Changes when the find bar should take the keyboard.
    private(set) var focusFind = 0
    /// The find bar is open before anything is typed.
    var findOpen = false

    @ObservationIgnored private var started = false
    @ObservationIgnored private var warnings: Task<Void, Never>?
    @ObservationIgnored private var redrawPlanned = false
    @ObservationIgnored private var rulesWanted = 0
    @ObservationIgnored private var pendingLinks: [String] = []
    @ObservationIgnored private var memory: DispatchSourceMemoryPressure?

    init(
        folder: URL, lists: URL, dangerousSites: URL, keychain: String = "app.privatebrowser.mac",
        blocker: ContentBlocker = ContentBlocker()
    ) {
        self.blocker = blocker
        self.lists = FilterLists(folder: lists)
        self.dangerousSites = dangerousSites
        platform = MacPlatform(folder: folder)
        storage = Storage(
            folder: folder, secrets: KeychainStore(service: keychain), platform: platform
        )
        engine = WebKitEngine(blocker: blocker)
        engine.events = self
        dialogs.browser = self
        engine.host = dialogs
    }

    // ---- what the views read

    var active: TabInfo? { snapshot.tabs.first { $0.id == snapshot.active } }
    /// The window shows either private or normal tabs, never both.
    var isPrivate: Bool { active?.private ?? false }
    var modeTabs: [TabInfo] { snapshot.tabs.filter { $0.private == isPrivate } }
    var otherModeCount: Int { snapshot.tabs.count - modeTabs.count }

    var policy: PolicyInfo {
        _ = revision
        return core?.policy() ?? defaultPolicy()
    }

    var theme: ThemeKind {
        _ = revision
        return core?.theme() ?? .system
    }

    func setTheme(_ theme: ThemeKind) {
        core?.setTheme(theme: theme)
        saveSettings()
    }

    func shields(_ tab: UInt64) -> ShieldsStatusInfo? {
        _ = revision
        return core?.shieldsStatus(tab: tab)
    }

    // ---- launch

    func start() async {
        guard !started else { return }
        started = true
        do {
            try await launchCore()
        } catch {
            startFailed = true
        }
    }

    private func launchCore() async throws {
        let saved = try await storage.open()
        let core = try BrowserCore(engine: engine, shields: blocker, policy: defaultPolicy())
        try core.startFingerprinting(platform: platform)
        if let settings = saved.settings { _ = try? core.importSettings(bytes: settings) }
        core.setStatsDay(day: today())
        let roomy = ProcessInfo.processInfo.physicalMemory > 8 << 30
        _ = core.setLiveTabLimit(limit: roomy ? 16 : 8)
        let launch = try core.onLaunch(savedSession: saved.session, burnPending: saved.burnPending)
        self.core = core
        snapshot = launch.snapshot
        startWarnings(core)
        Task { await startShields(core) }
        watchMemory()
        if launch.clearHistory {
            if !(await finishBurn(core, cleared: launch.websiteDataCleared)) { say(Words.burnIncomplete) }
        } else if launch.saveSettings {
            saveSettings()
        }
        _ = try? core.closeInactiveTabs()
        refresh()
        let links = pendingLinks
        pendingLinks = []
        links.forEach(openLink)
        _ = try? await storage.withData { data in
            try data.warmUp()
            if let age = launch.expireHistoryOlderThanMs { _ = try data.expireHistory(maxAgeMs: age) }
        }
    }

    /// Pages wait until rules are in force: those of the last run, or on
    /// the first run the ones compiled now. They wait no longer than that:
    /// if there are no rules, the shield says so.
    private func startShields(_ core: BrowserCore) async {
        if await blocker.restore() { await releaseLoads() }
        await prepareRules(core)
    }

    /// Compile the lists the settings ask for. A newer call wins.
    private func prepareRules(_ core: BrowserCore) async {
        rulesWanted += 1
        let mine = rulesWanted
        shieldsUpdating = true
        let banners = core.policy().hideCookieBanners
        let lists = lists
        // Only compiling leaves the main thread: other core calls may reach
        // the engine, which lives there.
        let rules = await Task.detached(priority: .userInitiated) {
            try? core.compileRules(lists: lists.load(cookieBanners: banners))
        }.value
        guard mine == rulesWanted else { return }
        let installed = rules.map { (try? core.installRules(rules: $0)) != nil } ?? false
        let inForce = await blocker.settled()
        guard mine == rulesWanted else { return }
        shieldsFailed = !(installed && inForce)
        shieldsUpdating = false
        await releaseLoads()
    }

    /// Read the list of dangerous sites (ADR 0032).
    private func startWarnings(_ core: BrowserCore) {
        let site = core.siteGuard()
        engine.guardian = site
        let file = dangerousSites
        warnings = Task {
            let ready = await Task.detached(priority: .userInitiated) {
                (try? site.load(list: Data(contentsOf: file))) != nil
            }.value
            warningsFailed = !ready
        }
    }

    private func releaseLoads() async {
        await warnings?.value
        engine.releaseLoads()
    }

    private func watchMemory() {
        let source = DispatchSource.makeMemoryPressureSource(
            eventMask: [.warning, .critical], queue: .main
        )
        source.setEventHandler { [weak self] in
            MainActor.assumeIsolated {
                _ = try? self?.core?.onMemoryPressure()
                self?.refresh()
            }
        }
        source.resume()
        memory = source
    }

    // ---- what the views call

    func dispatch(_ command: BrowserCommand) {
        guarded { try $0.dispatch(command: command) }
    }

    func newTab(private isPrivate: Bool) {
        dispatch(.openTab(url: nil, private: isPrivate))
        focusAddress += 1
    }

    func editAddress() { focusAddress += 1 }

    func openFind() {
        guard active?.url != nil else { return }
        findOpen = true
        focusFind += 1
    }

    func closeFind() {
        findOpen = false
        if let tab = snapshot.active, active?.find != nil { dispatch(.stopFinding(tab: tab)) }
    }

    func submit(_ input: String) {
        guarded { [isPrivate, snapshot] in
            try $0.submitAddressBar(input: input, tab: snapshot.active, private: isPrivate)
        }
    }

    func open(_ url: String) {
        if let tab = snapshot.active {
            dispatch(.navigate(tab: tab, url: url))
        } else {
            dispatch(.openTab(url: url, private: false))
        }
    }

    func rows(for input: String) -> AddressBarInfo {
        guard let core else { return AddressBarInfo(rows: [], completion: nil) }
        let saved = (try? storage.data?.suggest(input: input, limit: Self.suggestions)) ?? []
        return core.addressBarRows(
            input: input, private: isPrivate, currentTab: snapshot.active, saved: saved,
            limit: Self.suggestions
        )
    }

    func openDangerousSite(_ tab: UInt64) {
        guarded { try $0.openDangerousSite(tab: tab) }
    }

    func continueOverHttp(_ tab: UInt64) {
        guarded { try $0.continueOverHttp(tab: tab) }
    }

    /// WebKit needs a few seconds for new rules; the page reloads after.
    func setShields(_ tab: UInt64, enabled: Bool) async {
        guard let core else { return }
        guarded { try $0.setSiteShields(tab: tab, enabled: enabled); return $0.snapshot() }
        saveSettings()
        shieldsUpdating = true
        let ok = await blocker.settled()
        shieldsUpdating = false
        shieldsFailed = !ok
        if core.snapshot().tabs.contains(where: { $0.id == tab }) { dispatch(.reload(tab: tab)) }
    }

    func setPolicy(_ policy: PolicyInfo) {
        guard let core else { return }
        let relist = policy.hideCookieBanners != core.policy().hideCookieBanners
        guarded { try $0.setPolicy(policy: policy); return $0.snapshot() }
        saveSettings()
        Task {
            if let age = core.historyMaxAgeMs() {
                _ = try? await storage.withData { try $0.expireHistory(maxAgeMs: age) }
            }
            if relist { await prepareRules(core) }
        }
    }

    func withData<T>(_ body: @escaping (BrowserData) throws -> T) async -> T? {
        (try? await storage.withData(body)) ?? nil
    }

    func setBookmark(_ url: String, title: String?, on: Bool) async {
        let done = await withData { data -> Bool in
            if on { try data.addBookmark(url: url, title: title) } else {
                _ = try data.removeBookmark(url: url)
            }
            return true
        }
        revision += 1
        say(done == true ? (on ? Words.bookmarkAdded : Words.bookmarkRemoved) : Words.failed)
    }

    enum ZoomStep { case larger, smaller, reset }

    func zoom(_ step: ZoomStep) {
        guard let core, let tab = snapshot.active else { return }
        let percent: UInt16?
        switch step {
        case .larger: percent = try? core.zoomIn(tab: tab)
        case .smaller: percent = try? core.zoomOut(tab: tab)
        case .reset: percent = try? core.resetZoom(tab: tab)
        }
        guard let percent else { return }
        say((Double(percent) / 100).formatted(.percent))
        saveSettings()
    }

    /// The next tab in this window's mode, or the one before.
    func step(_ by: Int) {
        let tabs = modeTabs
        guard let at = tabs.firstIndex(where: { $0.id == snapshot.active }) else { return }
        dispatch(.activateTab(tab: tabs[(at + by + tabs.count) % tabs.count].id))
    }

    func switchMode() {
        guard let core,
            let tab = core.recentTabs(private: !isPrivate, limit: 1).first
        else { return }
        dispatch(.activateTab(tab: tab))
    }

    /// Close every tab and erase history, website data and permissions.
    func burn() async {
        guard let core else { return }
        let marked = await withData { try $0.beginBurn(); return true } ?? false
        findOpen = false
        var burned = false
        if let state = try? core.dispatch(command: .burn) {
            snapshot = state
            burned = true
        }
        _ = core.takeHistoryUpdates()
        let done = await finishBurn(core, cleared: burned)
        say(done && marked ? Words.burnDone : Words.burnIncomplete)
        revision += 1
        refresh()
    }

    private func finishBurn(_ core: BrowserCore, cleared: Bool) async -> Bool {
        await engine.lastClear?.value
        // The rules on disk name the sites where shields were off.
        _ = await blocker.settled()
        let stored = await storage.finishBurn(
            settings: core.exportSettings(), engineCleared: cleared
        )
        return stored && cleared
    }

    func forgetSite(_ url: String) async {
        guard let core else { return }
        do {
            let plan = try core.forgetSite(pageUrl: url)
            await engine.lastClear?.value
            if plan.saveSettings { saveSettings() }
            let gone = try await storage.withData { try $0.forgetSite(site: plan.site) }
            say(gone == nil ? Words.forgetFailed : Words.forgetDone)
        } catch {
            say(Words.forgetFailed)
        }
        refresh()
    }

    /// A link from another app.
    func openLink(_ url: String) {
        if core == nil { pendingLinks.append(url) } else {
            dispatch(.openTab(url: url, private: false))
        }
    }

    func onForeground() {
        guard let core else { return }
        core.setStatsDay(day: today())
        if (try? core.closeInactiveTabs()) ?? 0 > 0 { refresh() }
    }

    /// The app may be ended any time after this: save the open tabs.
    func onBackground() {
        guard let core, !core.policy().clearOnExit else { return }
        let session = core.exportSession()
        storage.saveSoon(.session, session)
    }

    /// The user quits. Returns when everything is saved or erased.
    func onExit() async {
        guard let core else { return }
        let plan = core.onExit()
        if plan.clearHistory {
            _ = await finishBurn(core, cleared: plan.websiteDataCleared)
        } else {
            let visits = core.takeHistoryUpdates()
            _ = try? await storage.withData { try $0.record(updates: visits) }
            if plan.saveSettings { try? await storage.save(.settings, core.exportSettings()) }
            if plan.saveSession { try? await storage.save(.session, core.exportSession()) }
        }
    }

    func saveSettings() {
        guard let core else { return }
        let settings = core.exportSettings()
        revision += 1
        storage.saveSoon(.settings, settings)
    }

    func say(_ text: String) { notice = Notice(text: text) }

    // ---- inside

    private func refresh() {
        guard let now = core?.snapshot(), now != snapshot else { return }
        if now.active != snapshot.active { findOpen = false }
        snapshot = now
    }

    private func guarded(_ body: (BrowserCore) throws -> BrowserSnapshot) {
        guard let core else { return }
        do {
            let now = try body(core)
            if now.active != snapshot.active { findOpen = false }
            snapshot = now
        } catch let error as BrowserError {
            say(Words.message(for: error))
            refresh()
        } catch {
            say(Words.failed)
            refresh()
        }
    }

    /// Whole days since 1970 in the user's time zone.
    private func today() -> UInt32 {
        let now = Date()
        let local = now.timeIntervalSince1970 + Double(TimeZone.current.secondsFromGMT(for: now))
        return UInt32(max(0, local / 86_400))
    }
}

// MARK: - What the engine reports

extension Browser: EngineEvents {
    func onEngineEvent(_ event: EngineEventInfo) {
        // Never waits, even when the engine calls from inside a command.
        guard let core, core.handleEngineEvent(event: event), !redrawPlanned else { return }
        redrawPlanned = true
        later { [self] in
            redrawPlanned = false
            refresh()
            let visits = core.takeHistoryUpdates()
            if !visits.isEmpty { storage.recordSoon(visits) }
        }
    }

    func onNavigateRequested(tab: UInt64, url: String) {
        later { self.dispatch(.navigateFromPage(tab: tab, url: url)) }
    }

    func onNewTabRequested(url: String, private isPrivate: Bool) {
        later { self.dispatch(.openTab(url: url, private: isPrivate)) }
    }

    func onExternalLink(tab: UInt64, url: URL) async -> Bool {
        guard tab == snapshot.active else { return false }
        return await dialogs.openOtherApp(url, private: isPrivate)
    }

    func cleanLink(tab: UInt64, url: String, source: String) -> String? {
        core?.cleanLink(tab: tab, url: url, sourceUrl: source)
    }

    // Not from inside an engine callback: the command calls the engine back.
    private func later(_ body: @escaping @MainActor () -> Void) {
        DispatchQueue.main.async { MainActor.assumeIsolated(body) }
    }
}
