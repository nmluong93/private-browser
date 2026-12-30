package app.privatebrowser.adapters

import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.GeckoSessionSettings
import org.mozilla.geckoview.MediaSession
import uniffi.pb_ffi.TapInfo

/** A tap on a page at [at] (uptime), as the content script saw it. */
internal class PageTap(val link: String?, val closes: Boolean, val at: Long) {
    /** The page already tried to open a tab because of it. */
    var opened = false

    fun info() = TapInfo(link, closes, opened)

    companion object {
        /** A page reacts to a tap well within this time. */
        const val LEAVING_MS = 1_500L

        /** Longer than Gecko lets a page open tabs after a tap (5 s). */
        const val OPENING_MS = 6_000L
    }
}

/** One live tab: its Gecko session and what the adapter must remember. */
internal class GeckoTab(val id: ULong, val private: Boolean) {
    val session = GeckoSession(
        GeckoSessionSettings.Builder()
            .usePrivateMode(private)
            .useTrackingProtection(true)
            .suspendMediaWhenInactive(false)
            .build()
    )

    var canGoBack = false
    var canGoForward = false

    /** The page shown, or the one that failed to load. */
    var url: String? = null

    /** The page really on screen, as Gecko reports it: never a pending load. */
    var pageUrl: String? = null

    /** Gecko has no page to reload: load [url] again instead. */
    var mustLoad = false

    /** The user is moving through the tab's history. */
    var movingInHistory = false

    /** The address the core asked for, until the engine starts on it. */
    var requestedUrl: String? = null

    /** The host the core last loaded over plain HTTP here. */
    var httpHost: String? = null

    /** The core asked for a load that Gecko has not started yet. */
    var awaitingStart = false

    /** A real page is loading, not the blank one a new session starts on. */
    var loading = false

    /** The current load failed: ignore what the engine reports after it. */
    var failed = false
    var searching = false
    var muted = false
    var media: MediaSession? = null

    /** The user's last tap on the page, until another page loads. */
    var tap: PageTap? = null

    /** The WebExtension's id for this tab, once its page has said so. */
    var extensionTab: Int? = null
}
