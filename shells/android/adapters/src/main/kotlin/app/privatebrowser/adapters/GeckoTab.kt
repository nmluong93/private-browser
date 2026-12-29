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

    /** The address the core asked for, until the engine starts on it. */
    var requestedUrl: String? = null

    /** The host the core last loaded over plain HTTP here. */
    var httpHost: String? = null

    /** The current load failed: ignore what the engine reports after it. */
    var failed = false
    var searching = false
    var muted = false
    var media: MediaSession? = null

    /** The WebExtension's id for this tab, once its page has said so. */
    var extensionTab: Int? = null
}
