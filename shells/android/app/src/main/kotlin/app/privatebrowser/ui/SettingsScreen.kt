package app.privatebrowser.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import app.privatebrowser.Browser
import app.privatebrowser.BuildConfig
import app.privatebrowser.R
import uniffi.pb_ffi.HistoryRetentionKind
import uniffi.pb_ffi.PolicyInfo
import uniffi.pb_ffi.SearchEngineKind
import uniffi.pb_ffi.TabRetentionKind
import uniffi.pb_ffi.ThemeKind

@Composable
fun SettingsScreen(browser: Browser, back: () -> Unit) = ListScreen(R.string.settings, back) {
    val policy = key(browser.revision) { browser.core?.policy() } ?: return@ListScreen
    var shorten by remember { mutableStateOf<PolicyInfo?>(null) }
    val set = { next: PolicyInfo ->
        if (browser.core?.policyShortensHistory(next) == true) shorten = next
        else browser.setPolicy(next)
    }
    Column(Modifier.weight(1f).verticalScroll(rememberScrollState())) {
        Choice(
            R.string.set_theme, browser.theme,
            mapOf(
                ThemeKind.SYSTEM to R.string.theme_system,
                ThemeKind.LIGHT to R.string.theme_light,
                ThemeKind.DARK to R.string.theme_dark,
            ),
        ) { browser.chooseTheme(it) }
        Choice(
            R.string.set_search, policy.searchEngine,
            SearchEngineKind.entries.associateWith(::engineName),
            mapOf(SearchEngineKind.GOOGLE to R.string.search_google_detail),
        ) { set(policy.copy(searchEngine = it)) }
        HorizontalDivider()
        Toggle(R.string.set_https, policy.httpsOnly, R.string.set_https_detail) {
            set(policy.copy(httpsOnly = it))
        }
        Toggle(R.string.set_cookies, policy.blockThirdPartyCookies) {
            set(policy.copy(blockThirdPartyCookies = it))
        }
        Toggle(R.string.set_params, policy.stripTrackingParams, R.string.set_params_detail) {
            set(policy.copy(stripTrackingParams = it))
        }
        Toggle(R.string.set_fingerprint, policy.blockFingerprinting) {
            set(policy.copy(blockFingerprinting = it))
        }
        Toggle(R.string.set_gpc, policy.sendGpc, R.string.set_gpc_detail) {
            set(policy.copy(sendGpc = it))
        }
        Toggle(R.string.set_banners, policy.hideCookieBanners) {
            set(policy.copy(hideCookieBanners = it))
        }
        HorizontalDivider()
        Choice(
            R.string.set_history, policy.historyRetention,
            mapOf(
                HistoryRetentionKind.ONE_DAY to R.string.one_day,
                HistoryRetentionKind.ONE_WEEK to R.string.one_week,
                HistoryRetentionKind.ONE_MONTH to R.string.one_month,
                HistoryRetentionKind.THREE_MONTHS to R.string.three_months,
                HistoryRetentionKind.ONE_YEAR to R.string.one_year,
                HistoryRetentionKind.FOREVER to R.string.forever,
            ),
        ) { set(policy.copy(historyRetention = it)) }
        Choice(
            R.string.set_inactive, policy.closeInactiveTabs,
            mapOf(
                TabRetentionKind.NEVER to R.string.never,
                TabRetentionKind.ONE_DAY to R.string.after_one_day,
                TabRetentionKind.ONE_WEEK to R.string.after_one_week,
                TabRetentionKind.ONE_MONTH to R.string.after_one_month,
            ),
        ) { set(policy.copy(closeInactiveTabs = it)) }
        Toggle(R.string.set_exit, policy.clearOnExit, R.string.set_exit_detail) {
            set(policy.copy(clearOnExit = it))
        }
        HorizontalDivider()
        Text(
            stringResource(
                R.string.about, "${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE})",
            ),
            Modifier.padding(Space.medium),
            style = MaterialTheme.typography.bodySmall,
        )
    }
    shorten?.let { next ->
        AlertDialog(
            onDismissRequest = { shorten = null },
            text = { Text(stringResource(R.string.shorten_text)) },
            confirmButton = {
                TextButton({ browser.setPolicy(next); shorten = null }) {
                    Text(stringResource(R.string.shorten_yes))
                }
            },
            dismissButton = {
                TextButton({ shorten = null }) { Text(stringResource(R.string.cancel)) }
            },
        )
    }
}

internal fun engineName(engine: SearchEngineKind): Int = when (engine) {
    SearchEngineKind.DUCK_DUCK_GO -> R.string.search_duckduckgo
    SearchEngineKind.STARTPAGE -> R.string.search_startpage
    SearchEngineKind.BRAVE_SEARCH -> R.string.search_brave
    SearchEngineKind.MOJEEK -> R.string.search_mojeek
    SearchEngineKind.GOOGLE -> R.string.search_google
}

@Composable
private fun <T> Choice(
    title: Int,
    now: T,
    options: Map<T, Int>,
    details: Map<T, Int> = emptyMap(),
    pick: (T) -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    ListItem(
        headlineContent = { Text(stringResource(title)) },
        supportingContent = { options[now]?.let { Text(stringResource(it)) } },
        modifier = Modifier.clickable(role = Role.Button) { open = true },
    )
    if (!open) return
    AlertDialog(
        onDismissRequest = { open = false },
        title = { Text(stringResource(title)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                options.forEach { (value, label) ->
                    ListItem(
                        headlineContent = { Text(stringResource(label)) },
                        supportingContent = details[value]?.let { { Text(stringResource(it)) } },
                        leadingContent = { RadioButton(value == now, onClick = null) },
                        colors = seeThrough(),
                        modifier = Modifier.selectable(value == now, role = Role.RadioButton) {
                            open = false
                            pick(value)
                        },
                    )
                }
            }
        },
        confirmButton = {
            TextButton({ open = false }) { Text(stringResource(R.string.cancel)) }
        },
    )
}
