package app.privatebrowser.ui

import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.IntOffset
import app.privatebrowser.Browser
import app.privatebrowser.R
import app.privatebrowser.adapters.PlayerSeen
import uniffi.pb_ffi.TabInfo

/**
 * A download button on each video of the page that can be saved. They are
 * the app's own, over the page: the page cannot see, move or press them.
 * [choose] is called when the user has to choose or read something first.
 */
@Composable
fun PlayerButtons(browser: Browser, tab: TabInfo, choose: (PlayerSeen) -> Unit) {
    val players = browser.players.of(tab.id)
    if (players.isEmpty()) return
    // Left is left in every language: pages are not mirrored.
    BoxWithConstraints(Modifier.fillMaxSize(), contentAlignment = AbsoluteAlignment.TopLeft) {
        val button = with(LocalDensity.current) { Space.touch.roundToPx() }
        val width = constraints.maxWidth
        val height = constraints.maxHeight
        // Asked again when the page found another stream, and when a load
        // starts: the core then forgets the page.
        val saved = remember(players, browser.players.round(tab.id), tab.url, tab.loading) {
            players.filter { browser.videosOf(tab.id, it).isNotEmpty() }
                .sortedWith(compareBy({ it.y }, { it.x }))
        }
        saved.forEachIndexed { i, player ->
            val x = (player.x * width).toInt().coerceIn(0, maxOf(0, width - button))
            val y = (player.y * height).toInt().coerceIn(0, maxOf(0, height - button))
            FilledTonalIconButton(
                onClick = {
                    val found = browser.videosOf(tab.id, player)
                    if (!browser.videos.startSimple(found)) choose(player)
                },
                modifier = Modifier.absoluteOffset { IntOffset(x, y) }.size(Space.touch),
            ) {
                Icon(
                    painterResource(R.drawable.ic_download),
                    if (saved.size == 1) stringResource(R.string.video_this)
                    else stringResource(R.string.video_this_numbered, i + 1),
                )
            }
        }
    }
}
