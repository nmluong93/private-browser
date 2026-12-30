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
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Clear
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Star
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.PlatformImeOptions
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import app.privatebrowser.Browser
import app.privatebrowser.R
import uniffi.pb_ffi.AddressRowInfo
import uniffi.pb_ffi.BrowserCommand
import uniffi.pb_ffi.TabInfo

/** Rows and the text they answer. */
private class Answer(val input: String, val rows: List<AddressRowInfo>)

/** Typing an address or a search. Rows and what Enter does come from the core. */
@Composable
fun AddressScreen(browser: Browser, tab: TabInfo?, private: Boolean, close: () -> Unit) {
    // Another app's link can change the tab under this screen. What was
    // typed here may be private, so it goes in the same frame.
    val opened = remember { tab?.id }
    if (tab?.id != opened) {
        LaunchedEffect(Unit) { close() }
        return
    }
    val start = remember { tab?.url.orEmpty() }
    // All selected, with the cursor at the front so the host is in view.
    var field by remember { mutableStateOf(TextFieldValue(start, TextRange(start.length, 0))) }
    var draft by remember { mutableStateOf(AddressDraft(start)) }
    var answer by remember { mutableStateOf<Answer?>(null) }
    LaunchedEffect(draft.text, draft.completing) {
        val input = draft.text
        if (input.isBlank() || input == start) {
            answer = Answer("", browser.recentPages(private))
            return@LaunchedEffect
        }
        // Until the answer is there, the rows for the last text stay.
        val info = browser.suggestions(input, private, draft.completing)
        answer = Answer(input, info?.rows.orEmpty())
        draft = draft.completed(input, info?.completion)
    }

    fun put(text: String) {
        field = TextFieldValue(text, TextRange(text.length))
        draft = AddressDraft(text)
    }
    fun open(input: String) {
        if (input.isBlank()) return
        browser.submit(input, tab?.id, private)
        close()
    }

    Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().imePadding()) {
        val list = rememberLazyListState()
        LaunchedEffect(answer) { list.scrollToItem(0) }
        // The best row sits next to the field, nearest the thumb.
        LazyColumn(Modifier.weight(1f).fillMaxWidth(), list, reverseLayout = true) {
            val shown = answer ?: return@LazyColumn
            items(shown.rows) { row ->
                AddressRow(browser, row, shown.input, fillIn = ::put) {
                    when (row) {
                        is AddressRowInfo.SwitchToTab -> {
                            browser.dispatch(BrowserCommand.ActivateTab(row.tab))
                            close()
                        }
                        is AddressRowInfo.Page -> open(row.url)
                        is AddressRowInfo.Go -> open(row.url)
                        is AddressRowInfo.Search -> open(shown.input)
                    }
                }
            }
        }
        AddressInput(
            field, draft.rest, private,
            onChange = { new ->
                val next = draft.edited(new.text, new.selection == TextRange(new.text.length))
                // The draft kept its text: a delete that refused the completion.
                field = if (next.text == new.text) new
                else TextFieldValue(next.text, TextRange(next.text.length))
                draft = next
            },
            onClear = { put("") },
            onGo = { open(draft.enter) },
            onBack = close,
        )
    }
}

/** The field, where the toolbar's address was. */
@Composable
private fun AddressInput(
    value: TextFieldValue,
    rest: String,
    private: Boolean,
    onChange: (TextFieldValue) -> Unit,
    onClear: () -> Unit,
    onGo: () -> Unit,
    onBack: () -> Unit,
) {
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    val hint = stringResource(if (private) R.string.address_hint_private else R.string.address_hint)
    val highlight = SpanStyle(
        color = MaterialTheme.colorScheme.onSecondaryContainer,
        background = MaterialTheme.colorScheme.secondaryContainer,
    )
    Surface(color = MaterialTheme.colorScheme.surfaceContainer) {
        TextField(
            value = value,
            onValueChange = onChange,
            modifier = Modifier.fillMaxWidth().padding(Space.small).focusRequester(focus),
            placeholder = { Text(hint, maxLines = 1, overflow = TextOverflow.Ellipsis) },
            singleLine = true,
            shape = CircleShape,
            colors = TextFieldDefaults.colors(
                focusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHighest,
                unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHighest,
                focusedIndicatorColor = Color.Transparent,
                unfocusedIndicatorColor = Color.Transparent,
            ),
            leadingIcon = {
                IconButton(onBack) {
                    Icon(Icons.AutoMirrored.Default.ArrowBack, stringResource(R.string.close))
                }
            },
            trailingIcon = {
                if (value.text.isNotEmpty()) {
                    IconButton(onClear) {
                        Icon(Icons.Default.Clear, stringResource(R.string.clear))
                    }
                }
            },
            visualTransformation = remember(rest, highlight) { WithRest(rest, highlight) },
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.None,
                autoCorrectEnabled = false,
                keyboardType = KeyboardType.Uri,
                imeAction = ImeAction.Go,
                // Ask the keyboard not to learn addresses.
                platformImeOptions = PlatformImeOptions(NO_LEARNING),
            ),
            keyboardActions = KeyboardActions(onGo = { onGo() }),
        )
    }
}

/** The private IME option Gboard and others read as "no personal learning". */
private const val NO_LEARNING = "com.google.android.inputmethod.latin.noPersonalizedLearning"

/**
 * Draws the completion after the text. It is not in the text, so the
 * keyboard is never interrupted while the user types.
 */
private class WithRest(private val rest: String, private val style: SpanStyle) :
    VisualTransformation {
    override fun filter(text: AnnotatedString): TransformedText {
        if (rest.isEmpty()) return TransformedText(text, OffsetMapping.Identity)
        val shown = AnnotatedString.Builder(text).apply {
            pushStyle(style)
            append(rest)
            pop()
        }.toAnnotatedString()
        return TransformedText(shown, object : OffsetMapping {
            override fun originalToTransformed(offset: Int) = offset
            override fun transformedToOriginal(offset: Int) = offset.coerceAtMost(text.length)
        })
    }
}

@Composable
private fun AddressRow(
    browser: Browser,
    row: AddressRowInfo,
    input: String,
    fillIn: (String) -> Unit,
    onClick: () -> Unit,
) {
    val (title, detail) = when (row) {
        is AddressRowInfo.Go -> row.url to stringResource(R.string.row_go)
        is AddressRowInfo.Search -> input to
            browser.core?.policy()?.searchEngine?.let {
                stringResource(R.string.row_search_with, stringResource(engineName(it)))
            }
        is AddressRowInfo.SwitchToTab ->
            (row.title ?: row.url) to stringResource(R.string.row_switch)
        is AddressRowInfo.Page -> (row.title ?: displayHost(row.url)) to row.url
    }
    ListItem(
        headlineContent = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        supportingContent = detail?.let {
            { Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis) }
        },
        leadingContent = {
            when (row) {
                is AddressRowInfo.Go -> Icon(painterResource(R.drawable.ic_page), null)
                is AddressRowInfo.Search -> Icon(Icons.Default.Search, null)
                is AddressRowInfo.SwitchToTab -> Icon(painterResource(R.drawable.ic_tab), null)
                is AddressRowInfo.Page ->
                    if (row.bookmarked) {
                        Icon(Icons.Default.Star, stringResource(R.string.bookmark))
                    } else {
                        Icon(painterResource(R.drawable.ic_history), null)
                    }
            }
        },
        trailingContent = (row as? AddressRowInfo.Page)?.let {
            {
                IconButton({ fillIn(it.url) }) {
                    Icon(
                        painterResource(R.drawable.ic_fill_in),
                        stringResource(R.string.row_fill_in, title),
                    )
                }
            }
        },
        modifier = Modifier.clickable(onClick = onClick),
    )
}
