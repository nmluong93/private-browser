package app.privatebrowser

import androidx.compose.runtime.mutableStateMapOf
import app.privatebrowser.adapters.PlayerSeen
import app.privatebrowser.adapters.PlayersSeen

/**
 * Where open pages show videos, for the download buttons over them. In
 * memory only, and gone with the tab. Main thread only.
 */
class Players {
    /** [frames]: what each frame said last, and in which round. */
    private class Shown(val round: Long, val frames: Map<Long, PlayersSeen>) {
        val list = frames.values.flatMap { it.players }.take(MAX_SHOWN)
    }

    private val tabs = mutableStateMapOf<ULong, Shown>()

    /** Empty while the page of [tab] moves: buttons would trail behind it. */
    fun of(tab: ULong): List<PlayerSeen> = tabs[tab]?.list.orEmpty()

    /** Changes whenever the page was looked at again. */
    fun round(tab: ULong): Long = tabs[tab]?.round ?: 0

    fun on(tab: ULong, seen: PlayersSeen) {
        val now = tabs[tab]
        val frames = now?.frames.orEmpty()
        when {
            // The frames still have to answer: until then, or until
            // [settle], theirs stay, so that buttons do not blink.
            seen.top -> tabs[tab] = Shown(seen.round, mapOf(TOP to seen) + (frames - TOP))
            // The page has nothing to say, but a frame in it does.
            now == null || seen.round > now.round ->
                tabs[tab] = Shown(seen.round, frames + (seen.frame to seen))
            // Later than that is too late: it says where the video was.
            seen.round == now.round && (seen.frame in frames || frames.size < MAX_SHOWN) ->
                tabs[tab] = Shown(now.round, frames + (seen.frame to seen))
        }
    }

    /** The frames had time to answer in [round]: drop those that did not. */
    fun settle(tab: ULong, round: Long) {
        val now = tabs[tab]?.takeIf { it.round == round } ?: return
        val answered = now.frames.filterValues { it.round == round }
        if (answered.size < now.frames.size) tabs[tab] = Shown(round, answered)
    }

    fun moving(tab: ULong) {
        tabs[tab]?.let { tabs[tab] = Shown(it.round, emptyMap()) }
    }

    /** Another page loads in [tab]. */
    fun forget(tab: ULong) {
        tabs.remove(tab)
    }

    /** Forget all tabs but [open]. */
    fun keep(open: Set<ULong>) {
        if (tabs.isNotEmpty()) tabs.keys.retainAll(open)
    }

    private companion object {
        const val TOP = 0L
        const val MAX_SHOWN = 20
    }
}
