package app.privatebrowser.adapters

import org.json.JSONObject

/** A video that a page shows, in the page's own words: untrusted. */
data class PlayerSeen(
    val frame: Long,
    /** What it plays; for `BrowserCore::videos_of` only. */
    val url: String,
    /** Null while unknown, and for live video. */
    val durationMs: ULong?,
    /** Its top left corner on the screen, as a part (0 to 1) of the page's view. */
    val x: Float,
    val y: Float,
) {
    // Addresses are user data: never print them.
    override fun toString() = "PlayerSeen"
}

/**
 * The players of one [frame]. The top page starts a new [round]; the other
 * frames add theirs.
 */
class PlayersSeen(val round: Long, val frame: Long, val players: List<PlayerSeen>) {
    val top get() = frame == 0L

    companion object {
        /** As many as the extension reports, and its longest address. */
        private const val MAX_PLAYERS = 10
        private const val MAX_URL = 8_192

        fun read(message: JSONObject): PlayersSeen {
            val frame = message.optLong("frame", -1)
            val list = message.optJSONArray("players")
            val players = (0 until minOf(list?.length() ?: 0, MAX_PLAYERS)).mapNotNull { i ->
                val one = list?.optJSONObject(i) ?: return@mapNotNull null
                val url = one.optString("url")
                val x = one.optDouble("x")
                val y = one.optDouble("y")
                // Also false for a number that is none.
                if (url.length > MAX_URL || x !in 0.0..1.0 || y !in 0.0..1.0) return@mapNotNull null
                val ms = one.optLong("ms").takeIf { it > 0 }?.toULong()
                PlayerSeen(frame, url, ms, x.toFloat(), y.toFloat())
            }
            return PlayersSeen(message.optLong("round"), frame, players)
        }
    }
}
