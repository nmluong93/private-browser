package app.privatebrowser.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.ArrowForward
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Share
import androidx.compose.material.icons.filled.Star
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.graphics.vector.rememberVectorPainter
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.ImeAction
import app.privatebrowser.Browser
import app.privatebrowser.Notice
import app.privatebrowser.R
import kotlinx.coroutines.launch
import uniffi.pb_ffi.BrowserCommand
import uniffi.pb_ffi.FindInfo
import uniffi.pb_ffi.TabInfo

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MenuSheet(
    browser: Browser,
    tab: TabInfo?,
    private: Boolean,
    go: (Screen) -> Unit,
    showVideos: () -> Unit,
    close: () -> Unit,
) {
    var confirmBurn by remember { mutableStateOf(false) }
    if (confirmBurn) return BurnDialog(browser, close)
    val scope = rememberCoroutineScope()
    val url = tab?.url
    var bookmarked by remember { mutableStateOf(false) }
    LaunchedEffect(url) {
        bookmarked = url != null && browser.withData { it.isBookmarked(url) } == true
    }
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val hide = { scope.launch { sheet.hide() }.invokeOnCompletion { close() } }
    val run = { command: BrowserCommand -> browser.dispatch(command); hide() }
    // A new tab is for typing, so it opens ready for that.
    val newTab = { inPrivate: Boolean ->
        browser.dispatch(BrowserCommand.OpenTab(null, inPrivate))
        go(Screen.ADDRESS)
    }

    ModalBottomSheet(onDismissRequest = close, sheetState = sheet) {
        Column(Modifier.verticalScroll(rememberScrollState()).navigationBarsPadding()) {
            if (tab != null && url != null) {
                Row(Modifier.fillMaxWidth(), Arrangement.SpaceEvenly) {
                    IconButton({ run(BrowserCommand.GoBack(tab.id)) }, enabled = tab.canGoBack) {
                        Icon(Icons.AutoMirrored.Default.ArrowBack, stringResource(R.string.action_back))
                    }
                    IconButton(
                        { run(BrowserCommand.GoForward(tab.id)) }, enabled = tab.canGoForward,
                    ) {
                        Icon(
                            Icons.AutoMirrored.Default.ArrowForward,
                            stringResource(R.string.action_forward),
                        )
                    }
                    if (tab.loading) {
                        IconButton({ run(BrowserCommand.Stop(tab.id)) }) {
                            Icon(Icons.Default.Close, stringResource(R.string.action_stop))
                        }
                    } else {
                        IconButton({ run(BrowserCommand.Reload(tab.id)) }) {
                            Icon(Icons.Default.Refresh, stringResource(R.string.action_reload))
                        }
                    }
                }
            }
            Item(R.string.new_tab, rememberVectorPainter(Icons.Default.Add)) { newTab(false) }
            Item(R.string.new_private_tab, rememberVectorPainter(Icons.Default.Lock)) { newTab(true) }
            if (tab != null && url != null) {
                Item(
                    if (bookmarked) R.string.bookmark_remove else R.string.bookmark_add,
                    rememberVectorPainter(Icons.Default.Star),
                ) {
                    val title = tab.title
                    val added = !bookmarked
                    scope.launch {
                        browser.withData {
                            if (added) it.addBookmark(url, title) else it.removeBookmark(url)
                        }
                        browser.notice = Notice(
                            if (added) R.string.bookmark_added else R.string.bookmark_removed
                        )
                        hide()
                    }
                }
                Item(R.string.find_in_page, rememberVectorPainter(Icons.Default.Search)) {
                    // The core shows the bar once a search has started.
                    browser.page.findOpen = tab.id
                    close()
                }
                Toggle(R.string.desktop_site, tab.desktopMode, icon = painterResource(R.drawable.ic_desktop)) {
                    run(BrowserCommand.SetDesktopMode(tab.id, it))
                }
                if (tab.playingAudio || tab.muted) {
                    Item(
                        if (tab.muted) R.string.unmute else R.string.mute,
                        painterResource(R.drawable.ic_sound),
                    ) {
                        run(BrowserCommand.SetTabMuted(tab.id, !tab.muted))
                    }
                }
                // A page that plays without a video to save gets an explanation.
                val videos = remember(tab.id, url) {
                    browser.core?.videos(tab.id).orEmpty().isNotEmpty()
                }
                if (videos || tab.playingAudio) {
                    Item(R.string.videos, painterResource(R.drawable.ic_download), showVideos)
                }
                Item(R.string.share, rememberVectorPainter(Icons.Default.Share)) {
                    browser.page.share(url)
                    close()
                }
            }
            if (browser.videos.running.isNotEmpty()) {
                Item(R.string.downloads, painterResource(R.drawable.ic_download), showVideos)
            }
            if (browser.snapshot.canReopenClosedTab && !private) {
                Item(R.string.reopen_tab, painterResource(R.drawable.ic_reopen)) { run(BrowserCommand.ReopenClosedTab) }
            }
            Item(R.string.bookmarks, rememberVectorPainter(Icons.Default.Star)) { go(Screen.BOOKMARKS) }
            Item(R.string.history, painterResource(R.drawable.ic_history)) { go(Screen.HISTORY) }
            Item(R.string.settings, rememberVectorPainter(Icons.Default.Settings)) { go(Screen.SETTINGS) }
            Item(R.string.burn, rememberVectorPainter(Icons.Default.Delete)) { confirmBurn = true }
        }
    }
}

/** Rows take the color of the sheet or screen they are on. */
@Composable
internal fun seeThrough() = ListItemDefaults.colors(containerColor = Color.Transparent)

@Composable
internal fun Item(text: Int, icon: Painter? = null, onClick: () -> Unit) = ListItem(
    headlineContent = { Text(stringResource(text)) },
    leadingContent = icon?.let { { Icon(it, null) } },
    colors = seeThrough(),
    modifier = Modifier.clickable(role = Role.Button, onClick = onClick),
)

@Composable
internal fun Toggle(
    text: Int,
    on: Boolean,
    detail: Int? = null,
    icon: Painter? = null,
    set: (Boolean) -> Unit,
) = ListItem(
    leadingContent = icon?.let { { Icon(it, null) } },
    colors = seeThrough(),
    headlineContent = { Text(stringResource(text)) },
    supportingContent = detail?.let { { Text(stringResource(it)) } },
    trailingContent = { Switch(on, onCheckedChange = null) },
    modifier = Modifier.toggleable(on, role = Role.Switch, onValueChange = set),
)

@Composable
internal fun BurnDialog(browser: Browser, close: () -> Unit) = AlertDialog(
    onDismissRequest = close,
    title = { Text(stringResource(R.string.burn_title)) },
    text = { Text(stringResource(R.string.burn_text)) },
    confirmButton = {
        TextButton({ browser.burn(); close() }) { Text(stringResource(R.string.burn_confirm)) }
    },
    dismissButton = { TextButton(close) { Text(stringResource(R.string.cancel)) } },
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ShieldsSheet(browser: Browser, tab: TabInfo, close: () -> Unit) {
    val status = browser.revision.let { browser.core?.shieldsStatus(tab.id) }
    ModalBottomSheet(onDismissRequest = close) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = Space.medium).navigationBarsPadding(),
            verticalArrangement = Arrangement.spacedBy(Space.small),
        ) {
            Text(
                tab.url?.let(::displayHost).orEmpty(),
                style = MaterialTheme.typography.titleLarge,
            )
            val blocked = status?.blocked?.toInt() ?: 0
            Text(
                when {
                    browser.shieldsFailed -> stringResource(R.string.shields_failed)
                    status?.enabled == true ->
                        pluralStringResource(R.plurals.shields_on, blocked, blocked)
                    else -> stringResource(R.string.shields_off)
                }
            )
            if (status?.canToggle == true) {
                Toggle(R.string.shields_site, status.enabled, R.string.shields_site_detail) {
                    browser.setShields(tab.id, it)
                }
            } else {
                Text(
                    stringResource(R.string.shields_private),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            tab.url?.let { url ->
                if (!tab.private) {
                    TextButton({ browser.forgetSite(url); close() }) {
                        Text(stringResource(R.string.forget_site))
                    }
                }
            }
        }
    }
}

@Composable
fun FindBar(browser: Browser, tab: ULong, find: FindInfo?, close: () -> Unit) {
    var query by remember(tab) { mutableStateOf(find?.query.orEmpty()) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(tab) { focus.requestFocus() }
    Row(
        Modifier.fillMaxWidth().padding(Space.small),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        NoLearning {
            OutlinedTextField(
                query,
                {
                    query = it
                    browser.dispatch(BrowserCommand.FindInPage(tab, it))
                },
                Modifier.weight(1f).focusRequester(focus),
                label = { Text(stringResource(R.string.find_in_page)) },
                suffix = {
                    if (find != null) {
                        Text(
                            stringResource(
                                R.string.find_count, find.current.toInt(), find.total.toInt(),
                            )
                        )
                    }
                },
                singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(
                    onSearch = { browser.dispatch(BrowserCommand.FindNext(tab)) },
                ),
            )
        }
        IconButton({ browser.dispatch(BrowserCommand.FindPrevious(tab)) }) {
            Icon(Icons.Default.KeyboardArrowUp, stringResource(R.string.find_previous))
        }
        IconButton({ browser.dispatch(BrowserCommand.FindNext(tab)) }) {
            Icon(Icons.Default.KeyboardArrowDown, stringResource(R.string.find_next))
        }
        IconButton(close) {
            Icon(Icons.Default.Close, stringResource(R.string.find_close))
        }
    }
}
