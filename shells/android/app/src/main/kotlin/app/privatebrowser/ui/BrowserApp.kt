package app.privatebrowser.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import app.privatebrowser.Browser
import app.privatebrowser.R
import uniffi.pb_ffi.BrowserCommand

/** The screen on top of the page. */
enum class Screen { PAGE, ADDRESS, TABS, HISTORY, BOOKMARKS, SETTINGS }

@Composable
fun BrowserApp(browser: Browser, hideScreen: (Boolean) -> Unit) {
    val snapshot = browser.snapshot
    val active = snapshot.tabs.firstOrNull { it.id == snapshot.active }
    var screen by rememberSaveable { mutableStateOf(Screen.PAGE) }
    // The list the tabs screen shows, and what a new tab is when none is
    // open. The page itself always follows its own tab.
    var listPrivate by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(active?.id, screen) {
        if (screen != Screen.TABS) active?.let { listPrivate = it.private }
    }
    val privateMode = when {
        screen == Screen.TABS -> listPrivate
        else -> active?.private ?: listPrivate
    }
    // Set while drawing the frame, so no private frame is ever unprotected.
    SideEffect { hideScreen(privateMode) }

    BrowserTheme(private = privateMode) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surface) {
            if (browser.startFailed) {
                Box(Modifier.fillMaxSize().padding(Space.large), Alignment.Center) {
                    Text(stringResource(R.string.start_failed))
                }
                return@Surface
            }
            val back = { screen = Screen.PAGE }
            Box(Modifier.fillMaxSize()) {
                when (screen) {
                    Screen.PAGE -> PageScreen(browser, active, privateMode) { screen = it }
                    Screen.ADDRESS -> AddressScreen(browser, active, privateMode, back)
                    Screen.TABS -> TabsScreen(browser, privateMode, { listPrivate = it }) {
                        screen = it
                    }
                    Screen.HISTORY -> HistoryScreen(browser, privateMode, back)
                    Screen.BOOKMARKS -> BookmarksScreen(browser, privateMode, back)
                    Screen.SETTINGS -> SettingsScreen(browser, back)
                }
                Notices(browser, Modifier.align(Alignment.BottomCenter))
            }
            Asks(browser)
            BackHandler(screen != Screen.PAGE) { back() }
        }
    }
}

@Composable
private fun Notices(browser: Browser, modifier: Modifier) {
    val host = remember { SnackbarHostState() }
    val resources = LocalResources.current
    val notice = browser.notice
    LaunchedEffect(notice) {
        // Setting it to null also takes the last message off the screen.
        if (notice == null) return@LaunchedEffect
        val result = host.showSnackbar(
            message = resources.getString(notice.text),
            actionLabel = when {
                notice.undoClose -> resources.getString(R.string.undo)
                notice.refused != null -> resources.getString(R.string.popup_open)
                else -> null
            },
            duration = SnackbarDuration.Short,
        )
        if (browser.notice === notice) browser.notice = null
        if (result == SnackbarResult.ActionPerformed) {
            browser.dispatch(notice.refused ?: BrowserCommand.ReopenClosedTab)
        }
    }
    SnackbarHost(host, modifier.padding(bottom = Space.touch * 2))
}
