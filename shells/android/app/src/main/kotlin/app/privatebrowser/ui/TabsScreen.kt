package app.privatebrowser.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SecondaryTabRow
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import app.privatebrowser.Browser
import app.privatebrowser.Notice
import app.privatebrowser.R
import uniffi.pb_ffi.BrowserCommand
import uniffi.pb_ffi.TabInfo

/** The open tabs, normal and private apart. */
@Composable
fun TabsScreen(
    browser: Browser,
    private: Boolean,
    setPrivate: (Boolean) -> Unit,
    go: (Screen) -> Unit,
) {
    val snapshot = browser.snapshot
    val tabs = snapshot.tabs.filter { it.private == private }
    Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
        SecondaryTabRow(selectedTabIndex = if (private) 1 else 0) {
            Tab(!private, { setPrivate(false) }, text = { Text(stringResource(R.string.tabs)) })
            Tab(private, { setPrivate(true) }, text = { Text(stringResource(R.string.tabs_private)) })
        }
        if (tabs.isEmpty()) {
            Box(Modifier.weight(1f).fillMaxWidth().padding(Space.large), Alignment.Center) {
                Text(
                    stringResource(if (private) R.string.no_private_tabs else R.string.no_tabs),
                    textAlign = TextAlign.Center,
                )
            }
        } else {
            // Opens at the current tab.
            val list = key(private) {
                val current = tabs.indexOfFirst { it.id == snapshot.active }
                rememberLazyListState(current.coerceAtLeast(0))
            }
            LazyColumn(Modifier.weight(1f).fillMaxWidth(), list) {
                items(tabs, key = { it.id.toLong() }) { tab ->
                    TabRow(tab, tab.id == snapshot.active, Modifier.animateItem(), {
                        browser.dispatch(BrowserCommand.ActivateTab(tab.id))
                        go(Screen.PAGE)
                    }) {
                        browser.dispatch(BrowserCommand.CloseTab(tab.id))
                        // Private tabs cannot come back, by design.
                        if (!tab.private && tab.url != null) {
                            browser.notice = Notice(R.string.tab_closed, undoClose = true)
                        }
                    }
                }
            }
        }
        Row(Modifier.fillMaxWidth().padding(Space.medium)) {
            Button(
                {
                    browser.dispatch(BrowserCommand.OpenTab(null, private))
                    go(Screen.ADDRESS)
                },
                Modifier.weight(1f),
            ) {
                Icon(Icons.Default.Add, null)
                Text(
                    stringResource(if (private) R.string.new_private_tab else R.string.new_tab),
                    Modifier.padding(start = Space.small),
                )
            }
        }
    }
}

@Composable
private fun TabRow(
    tab: TabInfo,
    active: Boolean,
    modifier: Modifier,
    onOpen: () -> Unit,
    onClose: () -> Unit,
) {
    val name = tab.title ?: tab.url?.let(::displayHost) ?: stringResource(R.string.new_tab)
    ListItem(
        headlineContent = { Text(name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        supportingContent = tab.url?.let {
            { Text(displayHost(it), maxLines = 1, overflow = TextOverflow.StartEllipsis) }
        },
        trailingContent = {
            IconButton(onClose) {
                Icon(Icons.Default.Close, stringResource(R.string.close_tab_named, name))
            }
        },
        colors = if (active) {
            ListItemDefaults.colors(containerColor = MaterialTheme.colorScheme.secondaryContainer)
        } else {
            ListItemDefaults.colors()
        },
        modifier = modifier.clickable(onClick = onOpen).semantics { selected = active },
    )
}
