package app.privatebrowser

import android.app.ActivityManager
import android.app.Application
import android.app.UiModeManager
import android.content.ComponentName
import android.content.Intent
import android.net.Uri
import android.os.Build
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.Lifecycle
import app.privatebrowser.adapters.AndroidPlatform
import app.privatebrowser.adapters.EngineEvents
import app.privatebrowser.adapters.GeckoEngine
import app.privatebrowser.adapters.KeystoreSecureStore
import app.privatebrowser.adapters.MediaLoader
import app.privatebrowser.adapters.MediaSeen
import app.privatebrowser.adapters.PlayerSeen
import app.privatebrowser.adapters.PlayersSeen
import app.privatebrowser.adapters.ShieldsExtension
import app.privatebrowser.adapters.ShieldsHost
import app.privatebrowser.adapters.TabDelegates
import java.io.File
import java.util.TimeZone
import kotlin.coroutines.resume
import kotlin.system.exitProcess
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import org.mozilla.geckoview.GeckoResult
import org.mozilla.geckoview.GeckoRuntime
import org.mozilla.geckoview.GeckoRuntimeSettings
import uniffi.pb_ffi.AddressBarInfo
import uniffi.pb_ffi.AddressRowInfo
import uniffi.pb_ffi.BrowserCommand
import uniffi.pb_ffi.BrowserCore
import uniffi.pb_ffi.BrowserException
import uniffi.pb_ffi.BrowserSnapshot
import uniffi.pb_ffi.EngineEventInfo
import uniffi.pb_ffi.ErrorActionKind
import uniffi.pb_ffi.FoundVideo
import uniffi.pb_ffi.PolicyInfo
import uniffi.pb_ffi.SealedFileKind
import uniffi.pb_ffi.SuggestionInfo
import uniffi.pb_ffi.ThemeKind
import uniffi.pb_ffi.defaultPolicy

/** A short message for the user, with an optional way to take it back. */
data class Notice(
    val text: Int,
    val undoClose: Boolean = false,
    /** The new tab that was refused: offer to open it after all. */
    val refused: BrowserCommand.OpenTab? = null,
    /** The tab that asked for [refused]; the offer ends with it. */
    val from: ULong? = null,
)

/**
 * Connects the core to Gecko, the encrypted files and the screens. It holds
 * no browser state of its own: screens draw [snapshot] and send commands.
 * Main thread only.
 */
class Browser(private val app: Application) : EngineEvents, ShieldsHost {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val platform = AndroidPlatform(app)
    private val storage =
        Storage(File(app.noBackupFilesDir, "browser"), KeystoreSecureStore(app), platform)
    private val engineFiles = EngineFiles(
        listOf(File(app.filesDir, "mozilla"), app.cacheDir),
        mark = File(app.noBackupFilesDir, "erase-engine-files"),
        trash = File(app.noBackupFilesDir, "trash"),
    )
    private val shields = ShieldsExtension()
    internal lateinit var runtime: GeckoRuntime
        private set
    lateinit var engine: GeckoEngine
        private set
    val page = PageUi()
    val videos = VideoDownloads(app, { MediaLoader(runtime) }) { notice = Notice(it) }
    val players = Players()

    /** Null until the core has started. */
    var core by mutableStateOf<BrowserCore?>(null)
        private set
    var snapshot by mutableStateOf(BrowserSnapshot(emptyList(), null, false))
        private set
    var notice by mutableStateOf<Notice?>(null)
    var theme by mutableStateOf(ThemeKind.SYSTEM)
        private set

    private var rulesFailed by mutableStateOf(false)
    private var blockerSilent by mutableStateOf(false)
    private var warningsFailed by mutableStateOf(false)
    private var rulesWanted = 0

    /** Ad blocking or site warnings could not start; the shield says so. */
    val shieldsFailed get() = rulesFailed || blockerSilent || warningsFailed
    var startFailed by mutableStateOf(false)
        private set

    /** Changes when settings or per-site choices do, to redraw them. */
    var revision by mutableIntStateOf(0)
        private set
    internal var pendingLink: String? = null
        private set

    /** Everything is being erased and the process ends: start nothing new. */
    private var leaving = false

    /**
     * Ends the process; [relaunch] opens the app again. Tests, which share
     * the process, replace this.
     */
    internal var endProcess: (relaunch: Boolean) -> Unit = { relaunch ->
        if (relaunch) {
            val again = Intent.makeRestartActivityTask(ComponentName(app, MainActivity::class.java))
            // A link that arrived meanwhile opens in the new process.
            pendingLink?.let { again.setAction(Intent.ACTION_VIEW).setData(Uri.parse(it)) }
            app.startActivity(again)
        }
        exitProcess(0)
    }
    private var started = false
    private var redrawPlanned = false

    fun start() {
        if (started) return
        started = true
        engineFiles.eraseIfMarked()?.let { erased ->
            notice = Notice(if (erased) R.string.burn_done else R.string.burn_incomplete)
        }
        scope.launch(Dispatchers.IO) { engineFiles.emptyTrash() }
        videos.cleanUp()
        runtime = createRuntime(app)
        val permissions = { tab: ULong -> TabPermissions(tab, this, page) }
        engine = GeckoEngine(runtime, TabDelegates(shields, page, page.prompts, permissions))
        engine.events = this
        page.prompts.onStay = { session ->
            engine.tabOf(session)?.let { later { dispatch(BrowserCommand.Stop(it)) } }
        }
        shields.host = this
        scope.launch {
            try {
                launchCore()
            } catch (_: BrowserException) {
                startFailed = true
            }
        }
    }

    private suspend fun launchCore() {
        val saved = storage.open()
        val core = BrowserCore(engine, shields, defaultPolicy())
        core.startFingerprinting(platform)
        saved.settings?.let { runCatching { core.importSettings(it) } }
        core.setStatsDay(today())
        core.setLiveTabLimit(liveTabs())
        val launch = core.onLaunch(saved.session, saved.burnPending)
        applyFingerprinting(core.policy())
        eraseOnExit(core.policy())
        applyTheme(core.theme())
        this.core = core
        snapshot = launch.snapshot
        forgetEnginePermissions(runtime)
        scope.launch { startShields(core) }
        if (launch.clearHistory) {
            val ok = finishBurn(core, launch.websiteDataCleared)
            if (!ok) notice = Notice(R.string.burn_incomplete)
        } else if (launch.saveSettings) {
            saveSettings()
        }
        core.closeInactiveTabs()
        refresh()
        pendingLink?.let(::openLink)
        pendingLink = null
        storage.withData { data ->
            data.warmUp()
            launch.expireHistoryOlderThanMs?.let(data::expireHistory)
        }
    }

    /**
     * Install the blocker and read the dangerous sites, then let pages load;
     * the filter lists compile meanwhile.
     */
    private suspend fun startShields(core: BrowserCore) {
        scope.launch { prepareRules(core) }
        val guard = core.siteGuard()
        engine.guard = guard
        shields.guard = guard
        val warnings = scope.async(Dispatchers.IO) {
            runCatching { guard.load(FilterLists.dangerousSites(app.assets)) }.isSuccess
        }
        blockerSilent = !shields.install(runtime).await()
        warningsFailed = !warnings.await()
        // Nothing else may do this: a page must not load before the blocker
        // listens, unless it never does.
        engine.releaseLoads()
    }

    /** Compile the lists the settings ask for. A newer call wins. */
    private suspend fun prepareRules(core: BrowserCore) {
        val mine = ++rulesWanted
        val matcher = runCatching {
            val banners = core.policy().hideCookieBanners
            // Only compiling leaves the main thread: other core calls may
            // reach the engine, which lives there.
            val rules = withContext(Dispatchers.Default) {
                core.compileRules(FilterLists.load(app.assets, banners))
            }
            if (mine != rulesWanted) return
            core.installRules(rules)
            core.requestMatcher()
        }.getOrNull()
        if (mine != rulesWanted) return
        rulesFailed = matcher == null
        shields.start(matcher)
    }

    // ---- what the screens call

    fun dispatch(command: BrowserCommand) = guarded { it.dispatch(command) }

    fun submit(input: String, tab: ULong?, private: Boolean) =
        guarded { it.submitAddressBar(input, tab, private) }

    /**
     * The address bar's rows for [input]. Saved pages are looked up on the
     * storage thread, so typing never waits for them.
     */
    suspend fun suggestions(
        input: String, private: Boolean, completing: Boolean,
    ): AddressBarInfo? {
        val saved = withData { it.suggest(input, SUGGESTIONS) }.orEmpty()
        currentCoroutineContext().ensureActive() // the user typed on
        val core = core ?: return null
        val tab = snapshot.active
        return if (completing) core.addressBarRows(input, private, tab, saved, SUGGESTIONS)
        else core.addressBarRowsAsTyped(input, private, tab, saved, SUGGESTIONS)
    }

    /** The address bar's rows before anything is typed. */
    suspend fun recentPages(private: Boolean): List<AddressRowInfo> {
        // One more than shown: the core leaves out the current page.
        val pages = withData { it.history(RECENT + 1u, 0u) }.orEmpty()
            .map { SuggestionInfo(it.url, it.title, bookmarked = false) }
        currentCoroutineContext().ensureActive() // the user typed meanwhile
        return core?.addressBarRecent(private, snapshot.active, pages, RECENT).orEmpty()
    }

    fun continueOverHttp(tab: ULong) = guarded { it.continueOverHttp(tab) }

    fun openDangerousSite(tab: ULong) = guarded { it.openDangerousSite(tab) }

    /** Away from the warning, the way its main button goes. */
    fun leaveWarning(tab: ULong) {
        val action = core?.errorPage(tab)?.primary ?: return
        dispatch(
            if (action == ErrorActionKind.RETURN_TO_PAGE) BrowserCommand.Stop(tab)
            else BrowserCommand.CloseTab(tab)
        )
    }

    fun setShields(tab: ULong, enabled: Boolean) {
        guarded { it.setSiteShields(tab, enabled); it.dispatch(BrowserCommand.Reload(tab)) }
        saveSettings()
    }

    fun setPolicy(policy: PolicyInfo) {
        val core = core ?: return
        val relist = policy.hideCookieBanners != core.policy().hideCookieBanners
        guarded { it.setPolicy(policy); it.snapshot() }
        applyFingerprinting(policy)
        eraseOnExit(policy)
        saveSettings()
        revision++
        scope.launch {
            core.historyMaxAgeMs()?.let { age -> storage.withData { it.expireHistory(age) } }
            if (relist) prepareRules(core)
        }
    }

    fun chooseTheme(choice: ThemeKind) {
        val core = core ?: return
        core.setTheme(choice)
        applyTheme(choice)
        saveSettings()
    }

    suspend fun <T> withData(block: (uniffi.pb_ffi.BrowserData) -> T): T? =
        runCatching { storage.withData(block) }.getOrNull()

    /**
     * Close every tab and erase history, website data and permissions. Ends
     * in a new process, because only that lets go of Gecko's files.
     */
    fun burn() {
        val core = core ?: return
        if (leaving) return
        leaving = true
        scope.launch {
            val planned = runCatching {
                engineFiles.eraseBeforeNextStart(EngineFiles.Reason.BURN)
            }.isSuccess
            val marked = runCatching { storage.withData { it.beginBurn() } }.getOrNull() != null
            // Can take seconds, so only once both marks are on disk: the
            // next start finishes the Burn if the app is closed meanwhile.
            stopDownloads()
            val burned = runCatching { snapshot = core.dispatch(BrowserCommand.Burn) }.isSuccess
            core.takeHistoryUpdates()
            finishBurn(core, burned)
            if (marked && planned) {
                // Whatever is not erased yet, the next start finishes and
                // reports, or says that it could not.
                eraseAndLeave()
            } else {
                notice = Notice(R.string.burn_incomplete)
                stay()
            }
            refresh()
        }
    }

    /** Both kinds at once, as each may wait for a server. */
    private suspend fun stopDownloads() = coroutineScope {
        launch { page.cancelDownloads() }
        launch { videos.cancelAll() }
    }

    private suspend fun finishBurn(core: BrowserCore, cleared: Boolean): Boolean {
        val engineCleared = engine.lastClear?.await() ?: true
        return storage.finishBurn(core.exportSettings(), cleared && engineCleared)
    }

    /** Gone at once; the next start erases what Gecko still writes. */
    private suspend fun eraseAndLeave() {
        withContext(Dispatchers.IO) { engineFiles.erase() }
        val visible = page.activity?.lifecycle?.currentState?.isAtLeast(Lifecycle.State.STARTED)
        endProcess(visible == true)
    }

    private fun stay() {
        leaving = false
        pendingLink?.let(::openLink)
        pendingLink = null
    }

    /** Also covers an app that Android stops without a word. */
    private fun eraseOnExit(policy: PolicyInfo) {
        runCatching {
            if (policy.clearOnExit) engineFiles.eraseBeforeNextStart(EngineFiles.Reason.EXIT)
            else engineFiles.keep()
        }
    }

    fun forgetSite(url: String) {
        val core = core ?: return
        scope.launch {
            val done = runCatching {
                val plan = core.forgetSite(url)
                val cleared = engine.lastClear?.await() ?: true
                storage.withData { it.forgetSite(plan.site) }
                if (plan.saveSettings) saveSettings()
                check(cleared)
            }
            notice = Notice(if (done.isSuccess) R.string.forget_done else R.string.forget_failed)
            refresh()
        }
    }

    /** A link from another app. */
    fun openLink(url: String) {
        if (core == null || leaving) pendingLink = url
        else dispatch(BrowserCommand.OpenTab(url, false))
    }

    fun onForeground() {
        val core = core ?: return
        core.setStatsDay(today())
        if ((runCatching { core.closeInactiveTabs() }.getOrNull() ?: 0u) > 0u) refresh()
    }

    /** The app may be stopped any time after this: save the open tabs. */
    fun onBackground() {
        val core = core ?: return
        if (leaving || core.policy().clearOnExit) return
        val session = core.exportSession()
        scope.launch { runCatching { storage.save(SealedFileKind.SESSION, session) } }
    }

    /** The user closed the app, rather than leaving it in the background. */
    fun onExit() {
        val core = core ?: return
        if (leaving) return
        val plan = core.onExit()
        refresh()
        if (!plan.clearHistory) return
        leaving = true
        scope.launch {
            stopDownloads()
            finishBurn(core, plan.websiteDataCleared)
            eraseAndLeave()
        }
    }

    fun onMemoryPressure() {
        runCatching { core?.onMemoryPressure() }
        refresh()
    }

    fun saveSettings() {
        val settings = core?.exportSettings() ?: return
        revision++
        scope.launch { runCatching { storage.save(SealedFileKind.SETTINGS, settings) } }
    }

    // ---- what the engine reports

    override fun onEngineEvent(event: EngineEventInfo) {
        val core = core ?: return
        if (event is EngineEventInfo.LoadStarted) players.forget(event.tab)
        // Never waits, even when the engine calls from inside a command.
        if (!core.handleEngineEvent(event) || redrawPlanned) return
        redrawPlanned = true
        later {
            redrawPlanned = false
            refresh()
            val visits = core.takeHistoryUpdates()
            if (visits.isNotEmpty()) scope.launch {
                runCatching { storage.withData { it.record(visits) } }
            }
        }
    }

    override fun onNavigateRequested(tab: ULong, url: String) = later {
        dispatch(BrowserCommand.NavigateFromPage(tab, url))
    }

    override fun onNewTabRequested(url: String, private: Boolean) = later {
        dispatch(BrowserCommand.OpenTab(url, private))
    }

    override fun onPopupBlocked(tab: ULong, url: String, private: Boolean) {
        onBlocked(tab, 1u)
        notice = Notice(R.string.popup_blocked, refused = BrowserCommand.OpenTab(url, private), from = tab)
    }

    override fun onExternalLink(tab: ULong, url: String) = page.onExternalLink(tab, url)

    override fun cleanLink(tab: ULong, url: String, source: String) =
        core?.cleanLink(tab, url, source)

    override fun onMedia(tab: ULong, media: MediaSeen) {
        core?.noteMedia(
            tab, media.page, media.document, media.url, media.contentType, media.player,
            media.frame,
        )
    }

    override fun onPlayers(tab: ULong, players: PlayersSeen) {
        this.players.on(tab, players)
        if (players.top) scope.launch {
            delay(FRAMES_MS)
            this@Browser.players.settle(tab, players.round)
        }
    }

    override fun onPlayersMoving(tab: ULong) = players.moving(tab)

    /** What the download button over [player] saves; nothing: no button. */
    fun videosOf(tab: ULong, player: PlayerSeen): List<FoundVideo> =
        core?.videosOf(tab, player.frame, player.url).orEmpty()

    // A slow phone: pages so far loaded unfiltered, and the shield said so.
    override fun onLateStart() {
        blockerSilent = false
    }

    override fun onBlocked(tab: ULong, count: UInt) =
        onEngineEvent(EngineEventInfo.RequestsBlocked(tab, count))

    // Not from inside an engine callback: the command calls the engine back.
    private fun later(block: () -> Unit) {
        scope.launch(Dispatchers.Main) { block() }
    }

    private fun refresh() {
        core?.let { snapshot = it.snapshot() }
        forgetClosed()
    }

    // What a private page said must not outlive its tab: here the address
    // of a pop-up and those of its videos.
    private fun forgetClosed() {
        players.keep(snapshot.tabs.mapTo(HashSet()) { it.id })
        val from = notice?.from ?: return
        if (snapshot.tabs.none { it.id == from }) notice = null
    }

    private fun guarded(block: (BrowserCore) -> BrowserSnapshot) {
        val core = core ?: return
        if (leaving) return
        try {
            snapshot = block(core)
            forgetClosed()
        } catch (e: BrowserException) {
            notice = Notice(messageFor(e))
            refresh()
        }
    }

    private fun applyFingerprinting(policy: PolicyInfo) {
        runtime.settings.setFingerprintingProtection(policy.blockFingerprinting)
        runtime.settings.setFingerprintingProtectionPrivateBrowsing(true)
    }

    /** Colors for the screens, the system's own parts and web pages. */
    private fun applyTheme(choice: ThemeKind) {
        theme = choice
        runtime.settings.setPreferredColorScheme(
            when (choice) {
                ThemeKind.SYSTEM -> GeckoRuntimeSettings.COLOR_SCHEME_SYSTEM
                ThemeKind.LIGHT -> GeckoRuntimeSettings.COLOR_SCHEME_LIGHT
                ThemeKind.DARK -> GeckoRuntimeSettings.COLOR_SCHEME_DARK
            }
        )
        // Android remembers it, so the next start opens in the right colors.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            app.getSystemService(UiModeManager::class.java).setApplicationNightMode(
                when (choice) {
                    ThemeKind.SYSTEM -> UiModeManager.MODE_NIGHT_AUTO
                    ThemeKind.LIGHT -> UiModeManager.MODE_NIGHT_NO
                    ThemeKind.DARK -> UiModeManager.MODE_NIGHT_YES
                }
            )
        }
    }

    private fun liveTabs(): UInt {
        val memory = app.getSystemService(ActivityManager::class.java)
        return if (memory.isLowRamDevice) 3u else 8u
    }

    private fun today(): UInt {
        val now = System.currentTimeMillis()
        return ((now + TimeZone.getDefault().getOffset(now)) / DAY_MS).toUInt()
    }

    private companion object {
        /** Long enough for the frames of a page to say where they are. */
        const val FRAMES_MS = 500L
        const val DAY_MS = 86_400_000L
        const val SUGGESTIONS = 8u
        const val RECENT = 6u
    }
}

/** Whether the engine's work succeeded. */
private suspend fun GeckoResult<Void>.await(): Boolean = suspendCancellableCoroutine { next ->
    accept({ next.resume(true) }, { next.resume(false) })
}

private fun messageFor(error: BrowserException): Int = when (error) {
    is BrowserException.InvalidUrl, is BrowserException.DisallowedScheme -> R.string.error_address
    is BrowserException.EmptyInput -> R.string.error_empty
    is BrowserException.InputTooLong -> R.string.error_too_long
    is BrowserException.TooManyTabs -> R.string.error_too_many_tabs
    is BrowserException.PrivateTab -> R.string.error_private_tab
    is BrowserException.BurnIncomplete -> R.string.burn_incomplete
    else -> R.string.error_generic
}
