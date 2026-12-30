package app.privatebrowser

import app.privatebrowser.adapters.PlayerSeen
import app.privatebrowser.adapters.PlayersSeen
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

class PlayersTest {
    private val players = Players()

    private fun seen(round: Long, frame: Long, vararg urls: String) =
        PlayersSeen(round, frame, urls.map { PlayerSeen(frame, it, null, 0f, 0f) })

    private fun shown(tab: ULong = 1u) = players.of(tab).map { it.url }

    @Test
    fun frames_add_to_what_the_page_shows_and_the_page_starts_anew() {
        players.on(1u, seen(1, 0, "a"))
        players.on(1u, seen(1, 5, "b"))
        players.on(1u, seen(1, 6, "c"))
        players.on(1u, seen(1, 5, "d"))
        assertEquals(listOf("a", "c", "d"), shown().sorted())
        // Those in frames stay until the frames answer, or do not in time.
        players.on(1u, seen(2, 0, "a"))
        assertEquals(listOf("a", "c", "d"), shown().sorted())
        players.on(1u, seen(2, 5, "e"))
        // Too late: it says where the video was before.
        players.on(1u, seen(1, 6, "f"))
        players.settle(1u, 1)
        assertEquals(listOf("a", "c", "e"), shown().sorted())
        players.settle(1u, 2)
        assertEquals(listOf("a", "e"), shown())
    }

    @Test
    fun regression_the_next_page_starts_without_the_last_ones_players() {
        players.on(1u, seen(50, 0, "a"))
        players.forget(1u)
        assertEquals(emptyList<String>(), shown())
        // It counts from the start again, and only a frame has a video.
        players.on(1u, seen(1, 5, "b"))
        assertEquals(listOf("b"), shown())
    }

    @Test
    fun a_moving_page_shows_none_until_it_is_looked_at_again() {
        players.on(1u, seen(1, 0, "a"))
        players.on(2u, seen(1, 0, "b"))
        players.moving(1u)
        players.moving(3u)
        assertEquals(emptyList<String>(), shown())
        assertEquals(listOf("b"), shown(2u))
        players.on(1u, seen(2, 0, "a"))
        assertEquals(listOf("a"), shown())
    }

    @Test
    fun closed_tabs_are_forgotten_and_the_list_is_bounded() {
        players.on(1u, seen(1, 0, "a"))
        for (frame in 1L..30L) players.on(2u, seen(1, frame, "b"))
        assertEquals(20, players.of(2u).size)
        players.keep(setOf(2u))
        assertEquals(emptyList<String>(), shown())
    }

    @Test
    fun addresses_are_never_printed() {
        assertFalse("${seen(1, 0, "https://a.example/").players}".contains("example"))
    }

    @Test
    fun only_a_sure_match_is_saved_without_asking() {
        val all = listOf("a", "b")
        assertEquals(listOf("b") to true, chooseOffers(all, listOf(false, true)))
        assertEquals(all to false, chooseOffers(all, listOf(true, true)))
        assertEquals(all to false, chooseOffers(all, listOf(null, true)))
        // The only stream found, but not known to be this player's.
        assertEquals(listOf("a") to false, chooseOffers(listOf("a"), listOf(null)))
        assertEquals(listOf("a") to false, chooseOffers(listOf("a"), listOf(false)))
        assertEquals(emptyList<String>() to false, chooseOffers(emptyList<String>(), emptyList()))
    }
}
