package app.privatebrowser.adapters

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PlayersSeenTest {
    private fun player(x: String, url: String = "https://a.example/v", ms: String = "5") =
        """{"url":"$url","ms":$ms,"x":$x,"y":0.5}"""

    private fun read(vararg players: String) = PlayersSeen.read(
        JSONObject("""{"frame":0,"round":3,"players":[${players.joinToString()}]}""")
    )

    @Test
    fun a_report_is_read() {
        val seen = read(player("0.25"), player("1", ms = "0"))
        assertTrue(seen.top)
        assertEquals(3L, seen.round)
        assertEquals(PlayerSeen(0, "https://a.example/v", 5u, 0.25f, 0.5f), seen.players[0])
        assertNull(seen.players[1].durationMs)
    }

    @Test
    fun nonsense_from_a_page_is_left_out() {
        val odd = listOf("-0.1", "1.1", "1e400", "\"x\"", "null").map { player(it) }
        val long = player("0", url = "https://a.example/" + "a".repeat(9_000))
        assertTrue(read(*odd.toTypedArray(), long, "7", "null").players.isEmpty())
        assertEquals(10, read(*Array(50) { player("0") }).players.size)
        val none = PlayersSeen.read(JSONObject("{}"))
        assertTrue(none.players.isEmpty() && !none.top)
    }
}
