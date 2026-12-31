package app.privatebrowser.adapters

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.pb_ffi.PageCosmetics
import uniffi.pb_ffi.RequestDecision
import uniffi.pb_ffi.RequestMatcherInterface
import uniffi.pb_ffi.ResourceKind

class RequestAnswersTest {
    /** Lets everything through. */
    private val matcher = object : RequestMatcherInterface {
        override fun decide(url: String, pageUrl: String, kind: ResourceKind) = RequestDecision.Allow
        override fun shouldBlock(url: String, pageUrl: String, kind: ResourceKind) = false
        override fun pageCosmetics(pageUrl: String): PageCosmetics = error("unused")
        override fun genericCosmetics(page: PageCosmetics, classes: List<String>, ids: List<String>) = ""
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

    private companion object {
        const val EVIL = "https://evil.example/"
    }
}
