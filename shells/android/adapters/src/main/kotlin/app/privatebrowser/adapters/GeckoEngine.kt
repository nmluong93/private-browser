package app.privatebrowser.adapters

import androidx.annotation.UiThread
import org.mozilla.geckoview.ContentBlocking
import org.mozilla.geckoview.GeckoResult
import org.mozilla.geckoview.GeckoRuntime
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.GeckoSessionSettings
import org.mozilla.geckoview.StorageController
import uniffi.pb_ffi.AdapterException
import uniffi.pb_ffi.EngineAdapter
import uniffi.pb_ffi.EngineCapabilitiesInfo
import uniffi.pb_ffi.EngineEventInfo
import uniffi.pb_ffi.EnginePrivacyInfo
import uniffi.pb_ffi.FindRequestInfo
import uniffi.pb_ffi.SiteGuardInterface
import uniffi.pb_ffi.registrableDomain

/** What the engine tells the app. All calls come on the main thread. */
interface EngineEvents {
    fun onEngineEvent(event: EngineEventInfo)

    /** A page wants plain HTTP: dispatch `NavigateFromPage`, the core decides. */
    fun onNavigateRequested(tab: ULong, url: String)

    /** A page opens [url] in a new tab. */
    fun onNewTabRequested(url: String, private: Boolean)

    /** A page tried to open an ad at [url] in a new tab. */
    fun onPopupBlocked(tab: ULong, url: String, private: Boolean)

    /** A phone, mail or SMS link tapped in [tab]. */
    fun onExternalLink(tab: ULong, url: String)
}

/**
 * `EnginePort` on GeckoView. Every method runs on the main thread, as
 * GeckoView requires; the app calls the core from there only.
 */
@UiThread
class GeckoEngine(private val runtime: GeckoRuntime, private val delegates: TabDelegates) :
    EngineAdapter {
    private val tabs = HashMap<ULong, GeckoTab>()
    private var httpsOnly = true

    /** Set before the first page loads. */
    var events: EngineEvents? = null

    /** Knows the dangerous sites. Its list is ready before [releaseLoads]. */
    var guard: SiteGuardInterface? = null

    /** The last deletion of website data; a Burn waits for it. */
    var lastClear: GeckoResult<Void>? = null
        private set

    /** Loads wait here until request blocking is in place. */
    private var heldLoads: ArrayList<() -> Unit>? = ArrayList()

    /** Request blocking is in place: start the loads that waited. */
    fun releaseLoads() {
        val held = heldLoads ?: return
        heldLoads = null
        held.forEach { it() }
    }

    /** The session to show for [id], or null for a tab without a page. */
    fun session(id: ULong): GeckoSession? = tabs[id]?.session

    /** The tab [session] belongs to, or null once it is closed. */
    fun tabOf(session: GeckoSession): ULong? =
        tabs.values.firstOrNull { it.session === session }?.id

    /** The top page really on screen in [id]: the one that asks for things. */
    fun pageUrl(id: ULong): String? = tabs[id]?.pageUrl

    internal fun tabs(): Collection<GeckoTab> = tabs.values

    override fun capabilities() = EngineCapabilitiesInfo(
        perRequestBlocking = true,
        declarativeRules = false,
        customDns = false,
        privateSessions = true,
        tabAudio = true,
    )

    override fun openTab(id: ULong, private: Boolean) {
        if (tabs.containsKey(id)) return
        val tab = GeckoTab(id, private)
        delegates.attach(tab, this)
        tab.session.open(runtime)
        tabs[id] = tab
    }

    override fun closeTab(id: ULong) {
        val tab = tab(id)
        tabs.remove(id)
        delegates.detach(tab)
        tab.session.close()
    }

    override fun loadUrl(id: ULong, url: String) {
        val tab = tab(id)
        tab.requestedUrl = url
        tab.url = url
        tab.movingInHistory = false
        tab.closingTap = null
        tab.awaitingStart = true
        tab.httpHost = if (url.startsWith("http://")) hostOf(url) else null
        whenProtected {
            // Closed or sent elsewhere while waiting.
            if (tabs[id] === tab && tab.requestedUrl == url) tab.session.loadUri(url)
        }
    }

    override fun goBack(id: ULong) {
        val tab = tab(id)
        if (!tab.canGoBack) return
        leaveError(tab)
        tab.movingInHistory = true
        tab.session.goBack()
    }

    override fun goForward(id: ULong) {
        val tab = tab(id)
        if (!tab.canGoForward) return
        leaveError(tab)
        tab.movingInHistory = true
        tab.session.goForward()
    }

    /** The page behind the error page is on screen again. */
    private fun leaveError(tab: GeckoTab) {
        if (!tab.failed) return
        tab.failed = false
        tab.refused = false
        tab.url = tab.pageUrl
    }

    /** The page behind a warning about a dangerous site, as it is by now. */
    internal fun leaveWarning(tab: GeckoTab) {
        if (!tab.refused) return
        leaveError(tab)
        tab.pageUrl?.let { report(EngineEventInfo.UrlChanged(tab.id, it)) }
    }

    override fun reload(id: ULong) {
        val tab = tab(id)
        whenProtected {
            val url = tab.url
            when {
                tabs[id] !== tab -> Unit
                // After a failed load or a dead process, Gecko's own reload
                // would reload nothing.
                (tab.failed || tab.mustLoad) && url != null -> {
                    tab.requestedUrl = url
                    tab.awaitingStart = true
                    tab.session.loadUri(url)
                }
                else -> tab.session.reload()
            }
        }
    }

    override fun stop(id: ULong) {
        val tab = tab(id)
        tab.awaitingStart = false
        leaveWarning(tab)
        tab.session.stop()
    }

    override fun applyPrivacy(settings: EnginePrivacyInfo) {
        httpsOnly = settings.httpsOnly
        val cookies =
            if (settings.blockThirdPartyCookies) {
                ContentBlocking.CookieBehavior.ACCEPT_FIRST_PARTY_AND_ISOLATE_OTHERS
            } else {
                ContentBlocking.CookieBehavior.ACCEPT_NON_TRACKERS
            }
        runtime.settings.contentBlocking
            .setCookieBehavior(cookies)
            .setCookieBehaviorPrivateMode(
                ContentBlocking.CookieBehavior.ACCEPT_FIRST_PARTY_AND_ISOLATE_OTHERS
            )
        runtime.settings.setGlobalPrivacyControl(settings.sendGpc)
    }

    override fun clearWebsiteData() {
        lastClear = runtime.storageController.clearData(StorageController.ClearFlags.ALL)
    }

    override fun clearSiteData(site: String) {
        lastClear = runtime.storageController.clearDataFromBaseDomain(
            registrableDomain(site),
            StorageController.ClearFlags.ALL,
        )
    }

    override fun find(id: ULong, request: FindRequestInfo) {
        val tab = tab(id)
        val finder = tab.session.finder
        val result = when (request) {
            is FindRequestInfo.Start -> {
                tab.searching = true
                finder.displayFlags = GeckoSession.FINDER_DISPLAY_HIGHLIGHT_ALL
                finder.find(request.query, 0)
            }
            FindRequestInfo.Next -> if (tab.searching) finder.find(null, 0) else return
            FindRequestInfo.Previous ->
                if (tab.searching) finder.find(null, GeckoSession.FINDER_FIND_BACKWARDS) else return
            FindRequestInfo.Stop -> {
                if (tab.searching) finder.clear()
                tab.searching = false
                return
            }
        }
        result.accept { found ->
            if (found == null || !tab.searching) return@accept
            report(
                EngineEventInfo.FindResult(
                    id,
                    found.current.coerceAtLeast(0).toUInt(),
                    found.total.coerceAtLeast(0).toUInt(),
                )
            )
        }
    }

    override fun setZoom(id: ULong, percent: UShort) {
        tab(id)
        // GeckoView has no public page zoom; pinch to zoom still works.
        throw AdapterException.Unsupported()
    }

    override fun setMuted(id: ULong, muted: Boolean) {
        val tab = tab(id)
        tab.muted = muted
        tab.media?.muteAudio(muted)
    }

    override fun setDesktopMode(id: ULong, desktop: Boolean) {
        val settings = tab(id).session.settings
        settings.userAgentMode =
            if (desktop) GeckoSessionSettings.USER_AGENT_MODE_DESKTOP
            else GeckoSessionSettings.USER_AGENT_MODE_MOBILE
        settings.viewportMode =
            if (desktop) GeckoSessionSettings.VIEWPORT_MODE_DESKTOP
            else GeckoSessionSettings.VIEWPORT_MODE_MOBILE
    }

    /** Start the session again after its content process died. */
    internal fun revive(tab: GeckoTab) {
        if (tabs[tab.id] !== tab) return
        tab.canGoBack = false
        tab.canGoForward = false
        tab.media = null
        tab.pageUrl = null
        tab.mustLoad = true
        if (!tab.session.isOpen) tab.session.open(runtime)
    }

    internal fun report(event: EngineEventInfo) {
        events?.onEngineEvent(event)
    }

    internal fun sort(tab: GeckoTab, request: GeckoSession.NavigationDelegate.LoadRequest) =
        sortMainLoad(
            url = request.uri,
            fromCore = request.uri == tab.requestedUrl,
            redirect = request.isRedirect,
            userGesture = request.hasUserGesture,
            httpsOnly = httpsOnly,
            httpAllowedHost = tab.httpHost,
        )

    /** Whether [url] is a dangerous site the user has not chosen to open. */
    internal fun refuses(tab: GeckoTab, url: String) =
        guard?.refuses(url, tab.private) == true

    private fun whenProtected(load: () -> Unit) {
        val held = heldLoads ?: return load()
        held.add(load)
        delegates.pageWaits()
    }

    private fun tab(id: ULong) = tabs[id] ?: throw AdapterException.UnknownTab(id)
}
