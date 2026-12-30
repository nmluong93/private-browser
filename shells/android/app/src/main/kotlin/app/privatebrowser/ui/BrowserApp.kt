package app.privatebrowser.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedContentTransitionScope
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.updateTransition
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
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
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.IntOffset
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

    BrowserTheme(privateMode, browser.theme) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surface) {
            if (browser.startFailed) {
                Box(Modifier.fillMaxSize().padding(Space.large), Alignment.Center) {
                    Text(stringResource(R.string.start_failed))
                }
                return@Surface
            }
            val focus = LocalFocusManager.current
            val keyboard = LocalSoftwareKeyboardController.current
            val show = { next: Screen ->
                // The keyboard goes together with the screen, or page, it was for.
                focus.clearFocus()
                if (next != Screen.ADDRESS) keyboard?.hide()
                screen = next
            }
            val back = { show(Screen.PAGE) }
            Box(Modifier.fillMaxSize()) {
                val moves = updateTransition(screen, label = "screen")
                // The page stays under the other screens, so coming back is
                // instant. Not a private page under the normal tabs: the
                // window is not protected there.
                if (active?.private != true || privateMode) {
                    PageScreen(
                        browser, active, active?.private ?: listPrivate,
                        front = screen == Screen.PAGE,
                        settled = screen == Screen.PAGE && moves.currentState == Screen.PAGE,
                        go = show,
                    )
                }
                moves.AnimatedContent(Modifier.fillMaxSize(), { screenChange() }) { shown ->
                    if (shown == Screen.PAGE) return@AnimatedContent
                    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surface) {
                        when (shown) {
                            Screen.PAGE -> Unit
                            Screen.ADDRESS -> AddressScreen(browser, active, privateMode, back)
                            // Always today's mode, also while it fades out: a
                            // private list must go when the window's protection does.
                            Screen.TABS ->
                                TabsScreen(browser, privateMode, { listPrivate = it }, show)
                            Screen.HISTORY -> HistoryScreen(browser, privateMode, back)
                            Screen.BOOKMARKS -> BookmarksScreen(browser, privateMode, back)
                            Screen.SETTINGS -> SettingsScreen(browser, back)
                        }
                    }
                }
                Notices(browser, Modifier.align(Alignment.BottomCenter))
            }
            Asks(browser)
            BackHandler(screen != Screen.PAGE) { back() }
        }
    }
}

/** Screens rise over the page and sink back; the address bar only fades. */
private fun AnimatedContentTransitionScope<Screen>.screenChange(): ContentTransform {
    val fade = tween<Float>(FADE_MS)
    val slide = tween<IntOffset>(SLIDE_MS)
    val still = Screen.ADDRESS in listOf(initialState, targetState)
    val enter = if (still) fadeIn(fade) else fadeIn(fade) + slideInVertically(slide) { it / RISE }
    val exit = when {
        // Another screen comes on top: nothing under it should shine through.
        targetState != Screen.PAGE -> ExitTransition.KeepUntilTransitionsFinished
        still -> fadeOut(fade)
        else -> fadeOut(fade) + slideOutVertically(slide) { it / RISE }
    }
    return ContentTransform(enter, exit, if (targetState == Screen.PAGE) 0f else 1f, null)
}

private const val FADE_MS = 150
private const val SLIDE_MS = 220
private const val RISE = 12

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
