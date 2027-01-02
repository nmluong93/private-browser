package app.privatebrowser.ui

import android.view.View
import android.view.ViewGroup
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imeAnimationTarget
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.viewinterop.AndroidView
import app.privatebrowser.Browser
import app.privatebrowser.R
import app.privatebrowser.adapters.PlayerSeen
import java.text.NumberFormat
import uniffi.pb_ffi.BrowserCommand
import uniffi.pb_ffi.LoadErrorKind
import uniffi.pb_ffi.TabInfo
import uniffi.pb_ffi.displayHost as coreDisplayHost

private enum class Sheet { NONE, MENU, SHIELDS, VIDEOS }

/**
 * The page and its toolbar. It also stays under the other screens: [front]
 * is false then, and [settled] only while nothing moves over it.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun PageScreen(
    browser: Browser,
    tab: TabInfo?,
    private: Boolean,
    front: Boolean,
    settled: Boolean,
    go: (Screen) -> Unit,
) {
    var sheet by remember { mutableStateOf(Sheet.NONE) }
    // The video whose button opened the sheet, or none from the menu.
    var player by remember { mutableStateOf<PlayerSeen?>(null) }
    val fullScreen = browser.page.fullScreen && tab != null

    val pull = rememberPullToReload(tab?.id)

    val finding = tab != null && (tab.find != null || browser.page.findOpen == tab.id)
    val stopFinding = {
        browser.page.findOpen = null
        if (tab?.find != null) browser.dispatch(BrowserCommand.StopFinding(tab.id))
    }

    val warned = tab?.loadError == LoadErrorKind.DANGEROUS_SITE
    BackHandler(front && tab != null && (fullScreen || finding || warned || tab.canGoBack)) {
        when {
            tab == null -> Unit
            fullScreen -> browser.engine.session(tab.id)?.exitFullScreen()
            finding -> stopFinding()
            warned -> browser.leaveWarning(tab.id)
            else -> browser.dispatch(BrowserCommand.GoBack(tab.id))
        }
    }

    // Only this screen's own keyboard moves the page, and in one step: a
    // page laid out again for every frame of the keyboard's way stutters.
    val keyboard = if (settled) WindowInsets.imeAnimationTarget else WindowInsets(0)
    val space =
        if (fullScreen) Modifier.fillMaxSize()
        else Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()
            .windowInsetsPadding(keyboard)
    // Under another screen, neither a keyboard nor a screen reader gets here.
    val hidden = Modifier.clearAndSetSemantics {}
        .focusProperties { onEnter = { cancelFocusChange() } }.focusGroup()
    Column(if (front) space else space.then(hidden)) {
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when {
                browser.core == null -> Unit // the first frame, before the core is up
                tab == null || tab.url == null -> StartPage(browser, private)
                else -> {
                    val canPull = front && !fullScreen && tab.loadError == null && !pull.reloading
                    GeckoPage(browser, tab.id, front, pull, canPull)
                    if (tab.loadError != null) ErrorPage(browser, tab)
                    else if (!fullScreen) PlayerButtons(browser, tab) {
                        player = it
                        sheet = Sheet.VIDEOS
                    }
                    PullIndicator(pull, tab.loading, Modifier.align(Alignment.TopCenter))
                }
            }
            // Over the page, not beside it, so the page never changes size.
            if (!fullScreen && tab != null) key(tab.id) {
                LoadProgress(tab, Modifier.align(Alignment.BottomCenter))
            }
        }
        if (fullScreen) return@Column
        if (tab != null && finding) {
            FindBar(browser, tab.id, tab.find, stopFinding)
        } else {
            Toolbar(
                browser, tab, private,
                onShields = { sheet = Sheet.SHIELDS },
                onAddress = { go(Screen.ADDRESS) },
                onTabs = { go(Screen.TABS) },
                onMenu = { sheet = Sheet.MENU },
            )
        }
    }

    val close = {
        sheet = Sheet.NONE
        player = null
    }
    when (sheet) {
        Sheet.NONE -> Unit
        Sheet.MENU -> MenuSheet(
            browser, tab, private, { close(); go(it) }, { sheet = Sheet.VIDEOS }, close,
        )
        Sheet.VIDEOS -> VideoSheet(browser, tab, player, close)
        Sheet.SHIELDS -> if (tab != null) ShieldsSheet(browser, tab, close) else close()
    }
}

@Composable
private fun LoadProgress(tab: TabInfo, modifier: Modifier) {
    val label = stringResource(R.string.loading)
    val progress by animateFloatAsState(tab.progress.toInt() / 100f, label = "progress")
    AnimatedVisibility(tab.loading, modifier, enter = fadeIn(), exit = fadeOut()) {
        LinearProgressIndicator(
            progress = { progress },
            modifier = Modifier.fillMaxWidth().semantics { contentDescription = label },
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun GeckoPage(
    browser: Browser, tab: ULong, front: Boolean, pull: PullToReload, canPull: Boolean,
) {
    val session = browser.engine.session(tab) ?: return
    val background = MaterialTheme.colorScheme.surface.toArgb()
    val threshold = with(LocalDensity.current) {
        PullToRefreshDefaults.PositionalThreshold.toPx()
    }
    AndroidView(
        factory = { context ->
            PageView(context, threshold).apply {
                // Keep the keyboard's suggestions and autofill as the system has them.
                importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_YES_EXCLUDE_DESCENDANTS
            }
        },
        modifier = Modifier.fillMaxSize(),
        onRelease = { it.releaseSession() },
        update = { view ->
            view.importantForAccessibility =
                if (front) View.IMPORTANT_FOR_ACCESSIBILITY_AUTO
                else View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
            view.descendantFocusability =
                if (front) ViewGroup.FOCUS_AFTER_DESCENDANTS
                else ViewGroup.FOCUS_BLOCK_DESCENDANTS
            view.isFocusable = front
            // Turning the line above off turns this off too, but not back on:
            // a tap would then give the page no focus, and so no keyboard.
            view.isFocusableInTouchMode = front
            if (!front) view.clearFocus()
            if (view.session !== session) {
                view.callOff() // still to the tab that was pulled
                view.releaseSession()
                // No white flash before a dark page.
                view.coverUntilFirstPaint(background)
                view.setSession(session)
            }
            view.canPull = canPull
            view.onPull = pull::pull
            view.onLetGo = { reload ->
                if (reload) browser.dispatch(BrowserCommand.Reload(tab))
                pull.letGo(reload)
            }
        },
    )
}

@Composable
private fun Toolbar(
    browser: Browser,
    tab: TabInfo?,
    private: Boolean,
    onShields: () -> Unit,
    onAddress: () -> Unit,
    onTabs: () -> Unit,
    onMenu: () -> Unit,
) {
    Surface(color = MaterialTheme.colorScheme.surfaceContainer) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = Space.small / 2, vertical = Space.small),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (tab?.url != null) ShieldButton(browser, tab, onShields)
            AddressField(tab, private, onAddress, Modifier.weight(1f))
            TabsButton(browser.snapshot.tabs.count { it.private == private }, onTabs)
            IconButton(onMenu) {
                Icon(Icons.Default.MoreVert, stringResource(R.string.menu))
            }
        }
    }
}

@Composable
private fun ShieldButton(browser: Browser, tab: TabInfo, onClick: () -> Unit) {
    // Reading the revision redraws the badge after a per-site change.
    val status = browser.revision.let { browser.core?.shieldsStatus(tab.id) }
    val on = status?.enabled == true && !browser.shieldsFailed
    val blocked = status?.blocked?.toInt() ?: 0
    val label =
        if (on) pluralStringResource(R.plurals.shields_on, blocked, blocked)
        else stringResource(R.string.shields_off)
    IconButton(onClick, Modifier.semantics { contentDescription = label }) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Icon(
                painterResource(if (on) R.drawable.ic_shield else R.drawable.ic_shield_off),
                contentDescription = null,
                modifier = Modifier.size(Space.badge),
                tint = if (on) MaterialTheme.colorScheme.primary
                else MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (on && blocked > 0) {
                Text(
                    if (blocked > 99) stringResource(R.string.many)
                    else NumberFormat.getInstance().format(blocked),
                    style = MaterialTheme.typography.labelSmall,
                )
            }
        }
    }
}

@Composable
private fun AddressField(
    tab: TabInfo?,
    private: Boolean,
    onClick: () -> Unit,
    modifier: Modifier,
) {
    val url = tab?.url
    val hint = stringResource(if (private) R.string.address_hint_private else R.string.address_hint)
    val insecure = url != null && url.startsWith("http://")
    Surface(
        modifier.heightIn(min = Space.touch)
            .clickable(role = Role.Button, onClickLabel = stringResource(R.string.address_edit)) {
                onClick()
            },
        shape = CircleShape,
        color = MaterialTheme.colorScheme.surfaceContainerHighest,
    ) {
        Row(
            Modifier.padding(horizontal = Space.medium),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Space.small),
        ) {
            if (private) {
                Text(
                    stringResource(R.string.private_label),
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.primary,
                )
            }
            if (insecure) {
                Text(
                    stringResource(R.string.not_secure),
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.error,
                )
            }
            Text(
                url?.let(::displayHost) ?: hint,
                Modifier.weight(1f),
                maxLines = 1,
                // The end of a host is the part that cannot be faked.
                overflow = if (url == null) TextOverflow.Ellipsis else TextOverflow.StartEllipsis,
                color = if (url == null) MaterialTheme.colorScheme.onSurfaceVariant
                else MaterialTheme.colorScheme.onSurface,
            )
        }
    }
}

/** The site as the core names it; nothing for an address without one. */
internal fun displayHost(url: String): String = coreDisplayHost(url).orEmpty()

@Composable
private fun TabsButton(count: Int, onClick: () -> Unit) {
    val label = pluralStringResource(R.plurals.tabs_open, count, count)
    IconButton(onClick, Modifier.semantics { contentDescription = label }) {
        Surface(
            shape = MaterialTheme.shapes.extraSmall,
            border = androidx.compose.foundation.BorderStroke(
                Space.small / 4, MaterialTheme.colorScheme.onSurfaceVariant,
            ),
            color = MaterialTheme.colorScheme.surfaceContainer,
        ) {
            Text(
                if (count > 99) stringResource(R.string.many)
                else NumberFormat.getInstance().format(count),
                Modifier.padding(horizontal = Space.small, vertical = Space.small / 4),
                style = MaterialTheme.typography.labelMedium,
            )
        }
    }
}

@Composable
private fun StartPage(browser: Browser, private: Boolean) {
    val stats = remember(browser.snapshot, browser.revision) { browser.core?.protectionStats() }
    Column(
        Modifier.fillMaxSize().padding(Space.large),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(
            painterResource(R.drawable.ic_shield), null,
            Modifier.size(Space.touch), tint = MaterialTheme.colorScheme.primary,
        )
        Spacer(Modifier.height(Space.medium))
        Text(
            stringResource(if (private) R.string.start_private_title else R.string.app_name),
            style = MaterialTheme.typography.headlineSmall,
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(Space.small))
        val total = stats?.blockedTotal?.toLong() ?: 0
        Text(
            when {
                private -> stringResource(R.string.start_private_text)
                total == 0L -> stringResource(R.string.start_text)
                else -> pluralStringResource(
                    R.plurals.blocked_total, total.coerceAtMost(Int.MAX_VALUE.toLong()).toInt(),
                    NumberFormat.getInstance().format(total),
                )
            },
            textAlign = TextAlign.Center,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}
