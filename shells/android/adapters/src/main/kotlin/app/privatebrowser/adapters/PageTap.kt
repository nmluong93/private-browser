package app.privatebrowser.adapters

import uniffi.pb_ffi.TapInfo

/** A tap on a page at [at] (uptime in ms), as the content script saw it. */
internal class PageTap(val link: String?, val closes: Boolean, val at: Long) {
    /** The page already tried to open a tab because of it. */
    var opened = false

    fun info() = TapInfo(link, closes, opened)

    /** A load the page starts at [now] is still about this tap. */
    fun mayLeave(now: Long) = now - at < LEAVING_MS

    /** A tab the page opens at [now] is still about this tap. */
    fun mayOpen(now: Long) = now - at < OPENING_MS

    private companion object {
        /** A page reacts to a tap well within this time. */
        const val LEAVING_MS = 1_500L

        /** Longer than Gecko lets a page open tabs after a tap (5 s). */
        const val OPENING_MS = 6_000L
    }
}
