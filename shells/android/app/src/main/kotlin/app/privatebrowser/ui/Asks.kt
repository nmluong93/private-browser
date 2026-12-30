package app.privatebrowser.ui

import android.content.ClipData
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import app.privatebrowser.Ask
import app.privatebrowser.Browser
import app.privatebrowser.R
import kotlinx.coroutines.launch
import uniffi.pb_ffi.BrowserCommand
import uniffi.pb_ffi.PermissionAnswerKind
import uniffi.pb_ffi.PermissionKind

/** The question on screen, if any: a link, a file, a permission. */
@Composable
fun Asks(browser: Browser) {
    when (val ask = browser.page.ask) {
        null -> Unit
        is Ask.Link -> LinkDialog(browser, ask)
        is Ask.OtherApp -> AlertDialog(
            onDismissRequest = browser.page::cancelAsk,
            title = { Text(stringResource(R.string.other_app_title)) },
            text = {
                Column {
                    Text(stringResource(R.string.other_app_text))
                    Text(ask.url, maxLines = 4, overflow = TextOverflow.Ellipsis)
                }
            },
            confirmButton = {
                TextButton({
                    browser.page.ask = null
                    browser.page.openExternally(ask.url)
                }) { Text(stringResource(R.string.other_app_yes)) }
            },
            dismissButton = {
                TextButton(browser.page::cancelAsk) { Text(stringResource(R.string.cancel)) }
            },
        )
        is Ask.Download -> AlertDialog(
            onDismissRequest = browser.page::cancelAsk,
            title = { Text(stringResource(R.string.download_title)) },
            text = { Text(ask.name) },
            confirmButton = {
                TextButton({
                    browser.page.ask = null
                    browser.page.download(ask)
                }) { Text(stringResource(R.string.download_yes)) }
            },
            dismissButton = {
                TextButton(browser.page::cancelAsk) { Text(stringResource(R.string.cancel)) }
            },
        )
        is Ask.Permission -> PermissionDialog(browser, ask)
    }
}

@Composable
private fun LinkDialog(browser: Browser, ask: Ask.Link) {
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    val open = { private: Boolean ->
        browser.page.ask = null
        browser.dispatch(BrowserCommand.OpenTab(ask.url, private))
    }
    AlertDialog(
        onDismissRequest = browser.page::cancelAsk,
        text = { Text(ask.url, maxLines = 4, overflow = TextOverflow.Ellipsis) },
        confirmButton = {
            Column {
                if (!ask.private) {
                    TextButton({ open(false) }) { Text(stringResource(R.string.link_new_tab)) }
                }
                TextButton({ open(true) }) { Text(stringResource(R.string.link_private_tab)) }
                TextButton({
                    scope.launch {
                        clipboard.setClipEntry(ClipEntry(ClipData.newPlainText("", ask.url)))
                        browser.page.ask = null
                    }
                }) { Text(stringResource(R.string.link_copy)) }
            }
        },
    )
}

@Composable
private fun PermissionDialog(browser: Browser, ask: Ask.Permission) {
    val answer = { kind: PermissionAnswerKind ->
        browser.page.ask = null
        ask.answer(kind)
    }
    val question = when (ask.what) {
        PermissionKind.CAMERA -> R.string.ask_camera
        PermissionKind.MICROPHONE -> R.string.ask_microphone
        PermissionKind.LOCATION -> R.string.ask_location
        PermissionKind.NOTIFICATIONS -> R.string.ask_notifications
    }
    AlertDialog(
        onDismissRequest = browser.page::cancelAsk,
        text = { Text(stringResource(question, ask.site)) },
        confirmButton = {
            // One style for every answer: no choice is pushed.
            Column {
                TextButton({ answer(PermissionAnswerKind.NOT_NOW) }) {
                    Text(stringResource(R.string.ask_not_now))
                }
                TextButton({ answer(PermissionAnswerKind.NEVER) }) {
                    Text(stringResource(R.string.ask_never))
                }
                TextButton({ answer(PermissionAnswerKind.ALLOW_ONCE) }) {
                    Text(stringResource(R.string.ask_once))
                }
                TextButton({ answer(PermissionAnswerKind.ALLOW_ALWAYS) }) {
                    Text(stringResource(R.string.ask_always))
                }
            }
        },
    )
}
