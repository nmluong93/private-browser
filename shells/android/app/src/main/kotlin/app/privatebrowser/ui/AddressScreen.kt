package app.privatebrowser.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Clear
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Star
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PlatformImeOptions
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import app.privatebrowser.Browser
import app.privatebrowser.R
import uniffi.pb_ffi.AddressRowInfo
import uniffi.pb_ffi.BrowserCommand
import uniffi.pb_ffi.TabInfo

/** Typing an address or a search. Rows and what Enter does come from the core. */
@Composable
fun AddressScreen(browser: Browser, tab: TabInfo?, private: Boolean, close: () -> Unit) {
    val start = tab?.url.orEmpty()
    var text by remember {
        mutableStateOf(TextFieldValue(start, TextRange(0, start.length)))
    }
    val info = remember(text.text) {
        if (text.text.isBlank() || text.text == start) null
        else browser.suggestions(text.text, private)
    }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }

    fun open(input: String) {
        if (input.isBlank()) return
        browser.submit(input, tab?.id, private)
        close()
    }

    Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().imePadding()) {
        LazyColumn(Modifier.weight(1f).fillMaxWidth(), reverseLayout = true) {
            items(info?.rows.orEmpty()) { row ->
                AddressRow(row) {
                    when (row) {
                        is AddressRowInfo.SwitchToTab ->
                            browser.dispatch(BrowserCommand.ActivateTab(row.tab))
                        is AddressRowInfo.Page -> browser.submit(row.url, tab?.id, private)
                        is AddressRowInfo.Go, is AddressRowInfo.Search ->
                            browser.submit(text.text, tab?.id, private)
                    }
                    close()
                }
            }
        }
        OutlinedTextField(
            value = text,
            onValueChange = { text = it },
            modifier = Modifier.fillMaxWidth().padding(Space.small).focusRequester(focus),
            label = { Text(stringResource(R.string.address_hint)) },
            singleLine = true,
            trailingIcon = {
                if (text.text.isNotEmpty()) {
                    IconButton({ text = TextFieldValue("") }) {
                        Icon(Icons.Default.Clear, stringResource(R.string.clear))
                    }
                }
            },
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.None,
                autoCorrectEnabled = false,
                keyboardType = KeyboardType.Uri,
                imeAction = ImeAction.Go,
                // Ask the keyboard not to learn addresses.
                platformImeOptions = PlatformImeOptions(NO_LEARNING),
            ),
            keyboardActions = KeyboardActions(onGo = { open(text.text) }),
        )
    }
}

/** The private IME option Gboard and others read as "no personal learning". */
private const val NO_LEARNING = "com.google.android.inputmethod.latin.noPersonalizedLearning"

@Composable
private fun AddressRow(row: AddressRowInfo, onClick: () -> Unit) {
    val (title, detail) = when (row) {
        is AddressRowInfo.Go -> row.url to stringResource(R.string.row_go)
        is AddressRowInfo.Search -> stringResource(R.string.row_search) to null
        is AddressRowInfo.SwitchToTab ->
            (row.title ?: row.url) to stringResource(R.string.row_switch)
        is AddressRowInfo.Page -> (row.title ?: row.url) to row.url
    }
    ListItem(
        headlineContent = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        supportingContent = detail?.let {
            { Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis) }
        },
        leadingContent = {
            val starred = row is AddressRowInfo.Page && row.bookmarked
            Icon(
                if (starred) Icons.Default.Star else Icons.Default.Search,
                if (starred) stringResource(R.string.bookmark) else null,
            )
        },
        modifier = Modifier.clickable(onClick = onClick),
    )
}
