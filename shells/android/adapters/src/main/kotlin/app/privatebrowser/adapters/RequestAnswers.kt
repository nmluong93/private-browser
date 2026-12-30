package app.privatebrowser.adapters

import org.json.JSONArray
import org.json.JSONObject
import uniffi.pb_ffi.OverlayInfo
import uniffi.pb_ffi.PageCosmetics
import uniffi.pb_ffi.RequestDecision
import uniffi.pb_ffi.RequestMatcherInterface
import uniffi.pb_ffi.ResourceKind
import uniffi.pb_ffi.TapInfo

/**
 * Answers the extension's questions with the core's matcher. Runs on a
 * background thread; messages come from the extension but carry data from
 * web pages, so every field is checked.
 *
 * Answers are JSON text: Gecko's reply channel carries plain values only and
 * drops an object without an error, which leaves the page waiting forever.
 */
internal class RequestAnswers(
    private val matcher: RequestMatcherInterface,
    /** `SiteGuard::refuses`: an address, and whether its tab is private. */
    private val refuses: (String, Boolean) -> Boolean,
) {
    /** The answer to one request, and whether it was blocked. */
    fun request(message: JSONObject): Pair<String, Boolean> {
        val url = message.optString("url")
        val page = message.optString("page")
        val kind = kind(message.optString("kind"))
        val answer = JSONObject()
        // Here too, because the engine's own question about frames may not
        // come again for a redirect.
        if (kind == ResourceKind.SUBDOCUMENT && refuses(url, message.optBoolean("private"))) {
            return answer.put("block", true).toString() to true
        }
        val decision = matcher.decide(url, page, kind)
        when (decision) {
            RequestDecision.Allow -> return answer.toString() to false
            RequestDecision.Block -> answer.put("block", true)
            is RequestDecision.Redirect -> answer.put("redirect", decision.dataUrl)
        }
        return answer.toString() to true
    }

    /**
     * Whether the page at [opener] may not open [url] in a new tab after
     * [tap]. Without a tap, only the lists decide.
     */
    fun blocksPopup(url: String, opener: String, tap: TapInfo?): Boolean =
        matcher.decide(url, opener, ResourceKind.POPUP) != RequestDecision.Allow ||
            (tap != null && matcher.refusesTab(url, opener, tap))

    /** Whether the page at [page] may not go to [url] itself after [tap]. */
    fun refusesLeaving(url: String, page: String, tap: TapInfo): Boolean =
        matcher.refusesLeaving(url, page, tap)

    /** Whether what [message] describes covers the page at [page] with an ad. */
    fun isAdOverlay(page: String, message: JSONObject): Boolean = matcher.isAdOverlay(
        page,
        OverlayInfo(
            letters = count(message, "letters"),
            usable = message.optBoolean("usable"),
            missing = count(message, "missing"),
            pictures = strings(message, "pictures").map { it.ifEmpty { null } },
            links = strings(message, "links"),
            afterTap = message.optBoolean("afterTap"),
            afterAd = message.optBoolean("afterAd"),
        ),
    )

    private fun count(message: JSONObject, key: String) =
        message.optInt(key).coerceAtLeast(0).toUInt()

    /** The stylesheet for a page that starts, with the state for [names]. */
    fun page(url: String): Pair<String, PageCosmetics> {
        val cosmetics = matcher.pageCosmetics(url)
        val answer = JSONObject()
            .put("css", cosmetics.hideCss())
            .put("generic", !cosmetics.genericHideOff())
            .put("overlays", cosmetics.overlays())
            .put("steps", JSONArray(cosmetics.proceduralRules()))
        return answer.toString() to cosmetics
    }

    /** The stylesheet for class and id names the page just added. */
    fun names(cosmetics: PageCosmetics, message: JSONObject): String =
        matcher.genericCosmetics(cosmetics, strings(message, "classes"), strings(message, "ids"))

    private fun strings(message: JSONObject, key: String): List<String> {
        val array = message.optJSONArray(key) ?: return emptyList()
        val count = minOf(array.length(), MAX_NAMES)
        return List(count) { array.optString(it) }
    }

    companion object {
        /** The core reads at most this many of each. */
        const val MAX_NAMES = 4096

        fun kind(name: String): ResourceKind = when (name) {
            "subdocument" -> ResourceKind.SUBDOCUMENT
            "script" -> ResourceKind.SCRIPT
            "stylesheet" -> ResourceKind.STYLESHEET
            "image" -> ResourceKind.IMAGE
            "font" -> ResourceKind.FONT
            "media" -> ResourceKind.MEDIA
            "xhr" -> ResourceKind.XHR
            "websocket" -> ResourceKind.WEB_SOCKET
            "ping" -> ResourceKind.PING
            else -> ResourceKind.OTHER
        }
    }
}
