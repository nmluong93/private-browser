package app.privatebrowser.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import app.privatebrowser.Browser
import app.privatebrowser.R
import app.privatebrowser.VideoDownload
import app.privatebrowser.VideoOffer
import java.text.NumberFormat
import uniffi.pb_ffi.QualityInfo
import uniffi.pb_ffi.TabInfo

/** The page's videos to save, and the downloads on their way. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun VideoSheet(browser: Browser, tab: TabInfo?, close: () -> Unit) {
    val offers by produceState<List<VideoOffer>?>(null, tab?.id, tab?.url) {
        val found = tab?.let { browser.core?.videos(it.id) }.orEmpty()
        value = browser.videos.offers(found)
    }
    var choosing by remember { mutableStateOf<VideoOffer?>(null) }
    val start = { offer: VideoOffer, quality: Int ->
        choosing = null
        browser.videos.start(offer, quality)
    }
    ModalBottomSheet(
        onDismissRequest = close,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
    ) {
        Column(Modifier.verticalScroll(rememberScrollState()).navigationBarsPadding()) {
            val open = choosing
            if (open != null) {
                Title(R.string.quality_title)
                open.qualities.forEachIndexed { i, quality ->
                    ListItem(
                        headlineContent = { Text(qualityName(quality)) },
                        colors = seeThrough(),
                        modifier = Modifier.clickable(role = Role.Button) { start(open, i) },
                    )
                }
                return@Column
            }
            if (browser.videos.running.isNotEmpty()) {
                Title(R.string.downloads)
                browser.videos.running.forEach {
                    // A private page's title stays among private tabs.
                    val name = if (it.private && tab?.private != true)
                        stringResource(R.string.video_from_private) else it.name
                    Running(it, name) { browser.videos.cancel(it) }
                }
            }
            if (tab?.url == null) return@Column
            Title(R.string.videos_title)
            val list = offers
            when {
                list == null -> Looking()
                list.isEmpty() -> Note(R.string.videos_none)
                else -> list.forEachIndexed { i, offer ->
                    Offer(offer, if (list.size > 1) i + 1 else null) {
                        if (offer.qualities.size > 1) choosing = offer else start(offer, 0)
                    }
                }
            }
            if (tab.private && !list.isNullOrEmpty()) Note(R.string.videos_private)
        }
    }
}

@Composable
private fun Title(text: Int) = Text(
    stringResource(text),
    Modifier.padding(horizontal = Space.medium, vertical = Space.small).semantics { heading() },
    style = MaterialTheme.typography.titleMedium,
)

@Composable
private fun Note(text: Int) = Text(
    stringResource(text),
    Modifier.padding(horizontal = Space.medium, vertical = Space.small),
    color = MaterialTheme.colorScheme.onSurfaceVariant,
)

@Composable
private fun Looking() {
    val label = stringResource(R.string.videos_looking)
    LinearProgressIndicator(
        Modifier.fillMaxWidth().padding(Space.medium).semantics { contentDescription = label },
    )
}

@Composable
private fun Offer(offer: VideoOffer, number: Int?, onClick: () -> Unit) {
    val name = offer.video.name()
    val best = offer.qualities.firstOrNull()?.takeIf { it.height != null }
    val detail = when {
        offer.problem != null -> stringResource(offer.problem)
        best != null -> stringResource(R.string.video_detail, offer.video.host(), qualityName(best))
        else -> offer.video.host()
    }
    ListItem(
        headlineContent = {
            Text(
                if (number == null) name else stringResource(R.string.video_numbered, number, name),
                maxLines = 2, overflow = TextOverflow.Ellipsis,
            )
        },
        supportingContent = { Text(detail) },
        leadingContent = { Icon(painterResource(R.drawable.ic_download), null) },
        colors = seeThrough(),
        modifier = Modifier.clickable(
            enabled = offer.problem == null, role = Role.Button, onClick = onClick,
        ),
    )
}

@Composable
private fun Running(download: VideoDownload, name: String, cancel: () -> Unit) = ListItem(
    headlineContent = { Text(name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
    supportingContent = {
        val bar = Modifier.fillMaxWidth().padding(vertical = Space.small)
        val progress = download.progress
        if (download.finishing) Text(stringResource(R.string.video_finishing))
        else if (progress == null) LinearProgressIndicator(bar)
        else LinearProgressIndicator({ progress }, bar)
    },
    trailingContent = {
        IconButton(cancel) {
            Icon(
                Icons.Default.Close, stringResource(R.string.video_cancel_named, name),
            )
        }
    },
    colors = seeThrough(),
)

@Composable
private fun qualityName(quality: QualityInfo): String {
    val height = quality.height
    val rate = quality.bitrate
    return when {
        height != null -> stringResource(R.string.quality_lines, height.toInt())
        rate != null -> stringResource(
            R.string.quality_rate,
            NumberFormat.getInstance().apply { maximumFractionDigits = 1 }
                .format(rate.toDouble() / 1_000_000),
        )
        else -> stringResource(R.string.quality_only)
    }
}
