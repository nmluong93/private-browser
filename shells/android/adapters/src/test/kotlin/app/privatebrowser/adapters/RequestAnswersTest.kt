package app.privatebrowser.adapters

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.pb_ffi.OverlayInfo
import uniffi.pb_ffi.PageCosmetics
import uniffi.pb_ffi.RequestDecision
import uniffi.pb_ffi.RequestMatcherInterface
import uniffi.pb_ffi.ResourceKind
import uniffi.pb_ffi.TapInfo

class RequestAnswersTest {
    private var described: OverlayInfo? = null

    /** Lets everything through that no close button opens. */
    private val matcher = object : RequestMatcherInterface {
        override fun decide(url: String, pageUrl: String, kind: ResourceKind) = RequestDecision.Allow
        override fun shouldBlock(url: String, pageUrl: String, kind: ResourceKind) = false
        override fun pageCosmetics(pageUrl: String): PageCosmetics = error("unused")
        override fun genericCosmetics(page: PageCosmetics, classes: List<String>, ids: List<String>) = ""
        override fun refusesTab(url: String, pageUrl: String, tap: TapInfo) = tap.closes
        override fun refusesLeaving(url: String, pageUrl: String, tap: TapInfo) = tap.closes
        override fun isAdOverlay(pageUrl: String, overlay: OverlayInfo): Boolean {
            described = overlay
            return true
        }
    }

    private fun blocked(url: String, kind: String, private: Boolean): Boolean {
        // Opened anyway in private tabs only.
        val answers = RequestAnswers(matcher) { asked, inPrivate -> asked == EVIL && !inPrivate }
        val message = JSONObject().put("url", url).put("kind", kind).put("private", private)
        return answers.request(message).second
    }

    @Test
    fun a_frame_from_a_dangerous_site_is_refused() {
        assertEquals(true, blocked(EVIL, "subdocument", private = false))
        assertEquals(false, blocked(EVIL, "subdocument", private = true))
        assertEquals(false, blocked("https://good.example/", "subdocument", private = false))
    }

    @Test
    fun a_new_tab_is_judged_by_the_tap_behind_it() {
        val answers = RequestAnswers(matcher) { _, _ -> false }
        val opens = { tap: TapInfo? -> !answers.blocksPopup("https://a.example/", EVIL, tap) }
        assertEquals(true, opens(null))
        assertEquals(true, opens(TapInfo(null, closes = false, opened = false)))
        assertEquals(false, opens(TapInfo(null, closes = true, opened = false)))
    }

    @Test
    fun what_a_page_says_about_its_window_is_checked() {
        val answers = RequestAnswers(matcher) { _, _ -> false }
        val message = JSONObject(
            """{"letters":-5,"missing":"x","usable":1,"pictures":["","https://a.example/"]}"""
        )
        answers.isAdOverlay(EVIL, message)
        val expected = OverlayInfo(
            letters = 0u, usable = false, missing = 0u,
            pictures = listOf(null, "https://a.example/"), links = emptyList(),
            afterTap = false, afterAd = false,
        )
        assertEquals(expected, described)
    }

    private companion object {
        const val EVIL = "https://evil.example/"
    }
}
