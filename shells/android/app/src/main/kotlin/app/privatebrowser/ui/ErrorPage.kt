package app.privatebrowser.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import app.privatebrowser.Browser
import app.privatebrowser.R
import uniffi.pb_ffi.BrowserCommand
import uniffi.pb_ffi.ErrorActionKind
import uniffi.pb_ffi.LoadErrorKind
import uniffi.pb_ffi.TabInfo

/** Why the page did not load; the core picks the buttons. */
@Composable
fun ErrorPage(browser: Browser, tab: TabInfo) {
    val page = browser.core?.errorPage(tab.id) ?: return
    val danger = page.error == LoadErrorKind.DANGEROUS_SITE
    val colors = MaterialTheme.colorScheme
    Surface(
        Modifier.fillMaxSize(),
        color = if (danger) colors.errorContainer else colors.surface,
        contentColor = if (danger) colors.onErrorContainer else colors.onSurface,
    ) {
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(Space.large),
            verticalArrangement = Arrangement.spacedBy(Space.medium, androidx.compose.ui.Alignment.CenterVertically),
        ) {
            Text(
                stringResource(title(page.error)),
                style = MaterialTheme.typography.headlineSmall,
            )
            Text(stringResource(advice(page.error)))
            Button({ act(browser, tab, page.primary) }) { Text(stringResource(label(page.primary))) }
            page.secondary?.let {
                val text =
                    if (danger) ButtonDefaults.textButtonColors(contentColor = colors.onErrorContainer)
                    else ButtonDefaults.textButtonColors()
                TextButton({ act(browser, tab, it) }, colors = text) { Text(stringResource(label(it))) }
            }
        }
    }
}

private fun act(browser: Browser, tab: TabInfo, action: ErrorActionKind) = when (action) {
    ErrorActionKind.RETRY -> browser.dispatch(BrowserCommand.Reload(tab.id))
    ErrorActionKind.GO_BACK -> browser.dispatch(BrowserCommand.GoBack(tab.id))
    ErrorActionKind.CLOSE_TAB -> browser.dispatch(BrowserCommand.CloseTab(tab.id))
    ErrorActionKind.CONTINUE_OVER_HTTP -> browser.continueOverHttp(tab.id)
    ErrorActionKind.RETURN_TO_PAGE -> browser.leaveWarning(tab.id)
    ErrorActionKind.OPEN_DANGEROUS_SITE -> browser.openDangerousSite(tab.id)
}

private fun label(action: ErrorActionKind) = when (action) {
    ErrorActionKind.RETRY -> R.string.action_retry
    ErrorActionKind.GO_BACK, ErrorActionKind.RETURN_TO_PAGE -> R.string.action_back
    ErrorActionKind.CLOSE_TAB -> R.string.action_close_tab
    ErrorActionKind.CONTINUE_OVER_HTTP -> R.string.action_http
    ErrorActionKind.OPEN_DANGEROUS_SITE -> R.string.action_dangerous
}

private fun title(error: LoadErrorKind) = when (error) {
    LoadErrorKind.OFFLINE -> R.string.load_offline
    LoadErrorKind.HOST_NOT_FOUND -> R.string.load_host
    LoadErrorKind.CONNECTION_FAILED -> R.string.load_connection
    LoadErrorKind.TIMED_OUT -> R.string.load_timeout
    LoadErrorKind.INSECURE_CONNECTION -> R.string.load_insecure
    LoadErrorKind.HTTPS_UNAVAILABLE -> R.string.load_https
    LoadErrorKind.DANGEROUS_SITE -> R.string.load_dangerous
    LoadErrorKind.OTHER -> R.string.load_other
}

private fun advice(error: LoadErrorKind) = when (error) {
    LoadErrorKind.OFFLINE -> R.string.load_offline_advice
    LoadErrorKind.HOST_NOT_FOUND -> R.string.load_host_advice
    LoadErrorKind.CONNECTION_FAILED, LoadErrorKind.TIMED_OUT, LoadErrorKind.OTHER ->
        R.string.load_retry_advice
    LoadErrorKind.INSECURE_CONNECTION -> R.string.load_insecure_advice
    LoadErrorKind.HTTPS_UNAVAILABLE -> R.string.load_https_advice
    LoadErrorKind.DANGEROUS_SITE -> R.string.load_dangerous_advice
}
