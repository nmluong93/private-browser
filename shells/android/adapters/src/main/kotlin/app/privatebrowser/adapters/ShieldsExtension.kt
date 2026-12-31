package app.privatebrowser.adapters

import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import java.util.concurrent.Executors
import org.json.JSONObject
import org.mozilla.geckoview.GeckoResult
import org.mozilla.geckoview.GeckoRuntime
import org.mozilla.geckoview.WebExtension
import uniffi.pb_ffi.AdapterException
import uniffi.pb_ffi.PageCosmetics
import uniffi.pb_ffi.RequestMatcherInterface
import uniffi.pb_ffi.RuleFormatKind
import uniffi.pb_ffi.ShieldsAdapter
import uniffi.pb_ffi.SiteGuardInterface

/** What the extension needs from the app, on the main thread. */
interface ShieldsHost {
    /** `BrowserCore::clean_link`. */
    fun cleanLink(tab: ULong, url: String, source: String): String?

    fun onBlocked(tab: ULong, count: UInt)

    /** A page loaded what may be a video: `BrowserCore::note_media`. */
    fun onMedia(tab: ULong, media: MediaSeen)

    /** Where the page now shows videos. */
    fun onPlayers(tab: ULong, players: PlayersSeen)

    /** The page moves: what [onPlayers] said is no longer true. */
    fun onPlayersMoving(tab: ULong)

    /** The extension started after [ShieldsExtension.install] gave up. */
    fun onLateStart()
}

/** What a page loaded, in the page's own words: untrusted. */
class MediaSeen(
    val page: String,
    val document: String,
    val url: String,
    val contentType: String,
    val player: Boolean,
    val frame: Long,
)

/**
 * `ShieldsTarget` through a WebExtension built into the app. The extension
 * asks about every request; the core's matcher answers on a background
 * thread. Until the rules are ready the answers wait, so a page opened
 * right after launch is protected too.
 */
class ShieldsExtension : ShieldsAdapter {
    private val main = Handler(Looper.getMainLooper())
    private val worker = Executors.newSingleThreadExecutor { Thread(it, "shields") }
    private var extension: WebExtension? = null
    private val tabs = HashSet<GeckoTab>()

    // Main thread only.
    private var answers: RequestAnswers? = null
    private val waiting = HeldQuestions<RequestAnswers?>(MAX_WAITING)
    private var released = false
    private val unreported = HashMap<Int, UInt>()

    var host: ShieldsHost? = null

    /** Knows the dangerous sites. Set before the first page loads. */
    @Volatile
    var guard: SiteGuardInterface? = null

    override fun acceptedFormats() = listOf(RuleFormatKind.PER_REQUEST_MATCHER)

    // The matcher follows the core by itself: there is nothing to load.
    override fun apply(format: RuleFormatKind, rules: ByteArray) {
        if (format != RuleFormatKind.PER_REQUEST_MATCHER) throw AdapterException.Unsupported()
    }

    private val listening = GeckoResult<Void>()

    /**
     * Install the extension. The result completes once its background
     * script sees every request, or fails if it never says so.
     *
     * On every launch but the first, Gecko starts that script only once a
     * tab is open, so the wait may last as long as the start page is shown.
     */
    fun install(runtime: GeckoRuntime): GeckoResult<Void> {
        runtime.webExtensionController.ensureBuiltIn(LOCATION, ID)
            .then { installed ->
                val it = checkNotNull(installed)
                extension = it
                it.setMessageDelegate(Background(), APP)
                tabs.forEach(::listen)
                // Gecko restarts the extension for this, so only the first
                // time; until then the extension does not say it is ready.
                if (it.metaData.allowedInPrivateBrowsing) GeckoResult.fromValue(it)
                else runtime.webExtensionController.setAllowedInPrivateBrowsing(it, true)
            }
            .accept({}, { failListening() })
        return listening
    }

    /** A page waits for the extension: from now on it has limited time. */
    internal fun pageWaits() {
        if (said || timed) return
        timed = true
        main.postDelayed({ failListening() }, READY_MS)
    }

    private var timed = false
    private var said = false
    private var late = false

    private fun failListening() {
        if (said) return
        said = true
        late = true
        listening.completeExceptionally(IllegalStateException("extension did not start"))
    }

    /**
     * The rules are ready, or, with null, could not be prepared: requests
     * then load unfiltered and the app says that blocking is off.
     */
    fun start(matcher: RequestMatcherInterface?) {
        answers = matcher?.let {
            RequestAnswers(it) { url, private -> guard?.refuses(url, private) == true }
        }
        released = true
        waiting.release(answers)
    }

    internal fun attach(tab: GeckoTab) {
        tabs.add(tab)
        listen(tab)
    }

    internal fun detach(tab: GeckoTab) {
        tabs.remove(tab)
        tab.extensionTab?.let(unreported::remove)
        val installed = extension ?: return
        tab.session.webExtensionController.setMessageDelegate(installed, null, APP)
    }

    private fun listen(tab: GeckoTab) {
        val installed = extension ?: return
        tab.session.webExtensionController.setMessageDelegate(installed, Page(tab), APP)
    }

    /** Run [work] on the worker once the rules are ready. */
    private fun answer(work: (RequestAnswers) -> Any): GeckoResult<Any> {
        val result = GeckoResult<Any>()
        val run = { ready: RequestAnswers? ->
            if (ready == null) {
                result.complete(null)
            } else {
                worker.execute {
                    // A failed answer lets the request through; it never
                    // stops the page from loading.
                    val value = runCatching { work(ready) }.getOrNull()
                    main.post { result.complete(value) }
                }
            }
        }
        if (released) run(answers) else waiting.hold(run) { result.complete(REFUSED) }
        return result
    }

    /**
     * Run [then] once the tap behind what [tab]'s page does now is known.
     * The page's own message about it goes another way than Gecko's report
     * of the load, so either may come first.
     */
    internal fun afterTap(tab: GeckoTab, then: () -> Unit) {
        if (answers == null || tab.tap?.mayLeave(SystemClock.uptimeMillis()) == true) return then()
        var done = false
        val once = {
            if (!done) {
                done = true
                then()
            }
        }
        tab.tapWaiters.add(once)
        main.postDelayed({
            tab.tapWaiters.remove(once)
            once()
        }, TAP_MS)
    }

    /**
     * Whether [tab]'s page may not go to [url] because of what was tapped.
     * After a close button, also where its own site sends it ([redirect]).
     */
    internal fun refusesLeaving(tab: GeckoTab, url: String, redirect: Boolean): Boolean {
        val tap = if (redirect) {
            tab.closingTap
        } else {
            tab.tap?.takeIf { it.mayLeave(SystemClock.uptimeMillis()) }
                .also { tab.closingTap = it?.takeIf(PageTap::closes) }
        }
        val page = tab.pageUrl
        // Closing may also mean going back.
        if (tap == null || page == null || url in tab.visited) return false
        return runCatching { answers?.refusesLeaving(url, page, tap.info()) }.getOrNull() ?: false
    }

    /** Tell [decided] whether [tab]'s page may not open [url] in a new tab. */
    internal fun checkPopup(tab: GeckoTab, url: String, decided: (blocked: Boolean) -> Unit) {
        val opener = (tab.pageUrl ?: tab.url).orEmpty()
        val tap = tab.tap?.takeIf { it.mayOpen(SystemClock.uptimeMillis()) }
        val info = tap?.info()
        tap?.opened = true
        val run = { ready: RequestAnswers? ->
            if (ready == null) {
                decided(false)
            } else {
                worker.execute {
                    val blocked = runCatching { ready.blocksPopup(url, opener, info) }.getOrDefault(false)
                    main.post { decided(blocked) }
                }
            }
        }
        if (released) run(answers) else waiting.hold(run) { decided(true) }
    }

    private fun bind(tab: GeckoTab, extensionTab: Int) {
        tabs.forEach { if (it !== tab && it.extensionTab == extensionTab) it.extensionTab = null }
        tab.extensionTab = extensionTab
        unreported.remove(extensionTab)?.let { host?.onBlocked(tab.id, it) }
    }

    /**
     * The tab behind a first load, before its page could say which it is:
     * the only new one that was asked to load this address. The page's own
     * message corrects a wrong guess.
     */
    private fun guess(extensionTab: Int, url: String): GeckoTab? =
        tabs.singleOrNull { it.extensionTab == null && it.requestedUrl == url }
            ?.also { bind(it, extensionTab) }

    /** Links and redirects only: not the core's own loads, reload or back. */
    private fun cleanable(tab: GeckoTab, url: String) =
        !tab.movingInHistory && url != tab.requestedUrl && url != tab.url

    /** The engine refused a frame before the extension could see its request. */
    internal fun frameRefused(tab: GeckoTab) {
        host?.onBlocked(tab.id, 1u)
    }

    private fun blocked(extensionTab: Int) {
        val tab = tabs.firstOrNull { it.extensionTab == extensionTab }
        if (tab != null) {
            host?.onBlocked(tab.id, 1u)
        } else if (unreported.size < MAX_UNREPORTED || extensionTab in unreported) {
            unreported.merge(extensionTab, 1u, UInt::plus)
        }
    }

    /** Messages about requests, from the extension's background script. */
    private inner class Background : WebExtension.MessageDelegate {
        override fun onMessage(
            nativeApp: String,
            message: Any,
            sender: WebExtension.MessageSender,
        ): GeckoResult<Any>? {
            if (message !is JSONObject || sender.environmentType != TRUSTED) return null
            val from = message.optInt("tab", -1)
            return when (message.optString("type")) {
                "request" -> answer { ready ->
                    val (answer, blocked) = ready.request(message)
                    if (blocked) main.post { blocked(from) }
                    answer
                }
                "ready" -> {
                    if (!said) {
                        said = true
                        listening.complete(null)
                    } else if (late) {
                        late = false
                        host?.onLateStart()
                    }
                    GeckoResult.fromValue(true)
                }
                "navigate" -> {
                    val url = message.optString("url")
                    val tab = tabs.firstOrNull { it.extensionTab == from } ?: guess(from, url)
                    val clean = tab?.takeIf { cleanable(it, url) }?.let {
                        host?.cleanLink(it.id, url, message.optString("source"))
                    }
                    // Wait for the rules here too: they also clean links.
                    answer {
                        JSONObject().apply { clean?.let { put("redirect", it) } }.toString()
                    }
                }
                "media" -> {
                    tabs.firstOrNull { it.extensionTab == from }?.let { tab ->
                        host?.onMedia(
                            tab.id,
                            MediaSeen(
                                page = message.optString("page"),
                                document = message.optString("document"),
                                url = message.optString("url"),
                                contentType = message.optString("contentType"),
                                player = message.optBoolean("player"),
                                frame = message.optLong("frame", -1),
                            ),
                        )
                    }
                    null
                }
                "players" -> {
                    tabs.firstOrNull { it.extensionTab == from }?.let {
                        host?.onPlayers(it.id, PlayersSeen.read(message))
                    }
                    null
                }
                "moving" -> {
                    tabs.firstOrNull { it.extensionTab == from }?.let {
                        host?.onPlayersMoving(it.id)
                    }
                    null
                }
                else -> null
            }
        }
    }

    /** Messages from the content script of one tab's page. */
    private inner class Page(private val tab: GeckoTab) : WebExtension.MessageDelegate {
        private var cosmetics: PageCosmetics? = null

        override fun onMessage(
            nativeApp: String,
            message: Any,
            sender: WebExtension.MessageSender,
        ): GeckoResult<Any>? {
            if (message !is JSONObject) return null
            if (message.optString("type") == "tap") {
                // From any frame: a tap on a player lands in one.
                tab.tap = PageTap(
                    link = message.optString("link").ifEmpty { null },
                    closes = message.optBoolean("closes"),
                    at = SystemClock.uptimeMillis(),
                )
                val waiting = tab.tapWaiters.toList()
                tab.tapWaiters.clear()
                waiting.forEach { it() }
                return null
            }
            if (!sender.isTopLevel) return null
            return when (message.optString("type")) {
                "bind" -> {
                    val id = message.optInt("tab", -1)
                    if (id >= 0) bind(tab, id)
                    null
                }
                "page" -> {
                    // A new page: the tap was on the one before. Gecko's own
                    // reports will not do: a load starts before the app is
                    // asked about it, and a page can change its address.
                    tab.tap = null
                    tab.closingTap = null
                    // The engine names the page; the message does not.
                    val url = sender.url
                    answer { ready ->
                        val (answer, state) = ready.page(url)
                        main.post { cosmetics = state }
                        answer
                    }
                }
                "names" -> {
                    val state = cosmetics ?: return null
                    answer { it.names(state, message) }
                }
                "overlay" -> {
                    val url = sender.url
                    answer { it.isAdOverlay(url, message) }
                }
                else -> null
            }
        }
    }

    private companion object {
        const val APP = "shields"
        const val ID = "shields@privatebrowser.app"
        const val LOCATION = "resource://android/assets/shields/"
        const val TRUSTED = WebExtension.MessageSender.ENV_TYPE_EXTENSION
        const val READY_MS = 15_000L

        /** Not noticed by the user, and far longer than a message takes. */
        const val TAP_MS = 200L

        /** More than any page needs. */
        const val MAX_WAITING = 2_000
        const val REFUSED = """{"block":true}"""
        const val MAX_UNREPORTED = 64
    }
}
