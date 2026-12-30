package app.privatebrowser.ui

import android.text.format.DateUtils
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import app.privatebrowser.Browser
import app.privatebrowser.R
import kotlinx.coroutines.launch

private const val PAGE = 200u

private class Row(val url: String, val title: String?, val detail: String)

@Composable
fun HistoryScreen(browser: Browser, private: Boolean, back: () -> Unit) {
    var rows by remember { mutableStateOf<List<Row>?>(null) }
    var limit by remember { mutableIntStateOf(PAGE.toInt()) }
    var version by remember { mutableIntStateOf(0) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(version, limit) {
        rows = browser.withData { it.history(limit.toUInt(), 0u) }.orEmpty().map {
            val time = DateUtils.getRelativeTimeSpanString(
                it.lastVisitMs.toLong(), System.currentTimeMillis(), DateUtils.HOUR_IN_MILLIS,
            )
            Row(it.url, it.title, "$time · ${displayHost(it.url)}")
        }
    }
    ListScreen(R.string.history, back) {
        if (!rows.isNullOrEmpty()) {
            TextButton({
                scope.launch { browser.withData { it.clearHistory() }; version++ }
            }, Modifier.padding(horizontal = Space.small)) {
                Text(stringResource(R.string.history_clear))
            }
        }
        Rows(
            rows, R.string.history_empty,
            onMore = { limit += PAGE.toInt() },
            onOpen = { open(browser, it, private); back() },
        ) { url -> scope.launch { browser.withData { it.deleteHistory(url) }; version++ } }
    }
}

@Composable
fun BookmarksScreen(browser: Browser, private: Boolean, back: () -> Unit) {
    var rows by remember { mutableStateOf<List<Row>?>(null) }
    var version by remember { mutableIntStateOf(0) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(version) {
        rows = browser.withData { it.bookmarks() }.orEmpty()
            .map { Row(it.url, it.title, displayHost(it.url)) }
    }
    ListScreen(R.string.bookmarks, back) {
        Rows(rows, R.string.bookmarks_empty, {}, { open(browser, it, private); back() }) { url ->
            scope.launch { browser.withData { it.removeBookmark(url) }; version++ }
        }
    }
}

private fun open(browser: Browser, url: String, private: Boolean) {
    val tab = browser.snapshot.tabs.firstOrNull {
        it.id == browser.snapshot.active && it.private == private
    }
    browser.submit(url, tab?.id, private)
}

@Composable
private fun ColumnScope.Rows(
    rows: List<Row>?,
    empty: Int,
    onMore: () -> Unit,
    onOpen: (String) -> Unit,
    onDelete: (String) -> Unit,
) {
    if (rows.isNullOrEmpty()) {
        Box(Modifier.weight(1f).fillMaxWidth().padding(Space.large), Alignment.Center) {
            if (rows == null) CircularProgressIndicator() else Text(stringResource(empty))
        }
        return
    }
    LazyColumn(Modifier.weight(1f)) {
        items(rows, key = { it.url }) { row ->
            ListItem(
                headlineContent = {
                    Text(row.title ?: row.url, maxLines = 1, overflow = TextOverflow.Ellipsis)
                },
                supportingContent = {
                    Text(row.detail, maxLines = 1, overflow = TextOverflow.Ellipsis)
                },
                trailingContent = {
                    IconButton({ onDelete(row.url) }) {
                        Icon(
                            Icons.Default.Delete,
                            stringResource(R.string.delete_named, row.title ?: row.url),
                        )
                    }
                },
                modifier = Modifier.animateItem().clickable { onOpen(row.url) },
            )
        }
        if (rows.size % PAGE.toInt() == 0) {
            item { LaunchedEffect(rows.size) { onMore() } }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ListScreen(title: Int, back: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxSize().navigationBarsPadding()) {
        TopAppBar(
            title = { Text(stringResource(title)) },
            navigationIcon = {
                IconButton(back) {
                    Icon(Icons.AutoMirrored.Default.ArrowBack, stringResource(R.string.close))
                }
            },
        )
        content()
    }
}
