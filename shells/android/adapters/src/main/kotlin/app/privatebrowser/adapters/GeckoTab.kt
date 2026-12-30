package app.privatebrowser.adapters

import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.GeckoSessionSettings
import org.mozilla.geckoview.MediaSession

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

    /** It failed because the app refused a dangerous site: no page went. */
    var refused = false
    var searching = false
    var muted = false
    var media: MediaSession? = null

    /** The user's last tap on the page, until another page loads. */
    var tap: PageTap? = null

    /** What waits for the word of a tap that is still on its way. */
    val tapWaiters = ArrayList<() -> Unit>()

    /**
     * The tap that closed something and still made the page load an address
     * of its own site: that address may lead on to the ad.
     */
    var closingTap: PageTap? = null

    /** The last address the page asked for: where [closingTap] may lead. */
    var detour: String? = null

    /** A [detour] that led to an ad: Gecko shows its empty answer instead. */
    var deadEnd: String? = null

    /** Addresses the tab can go back and forward to. */
    var visited: Set<String> = emptySet()

    /** The WebExtension's id for this tab, once its page has said so. */
    var extensionTab: Int? = null
}
