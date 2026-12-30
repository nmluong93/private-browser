package app.privatebrowser

import android.app.Application
import android.media.MediaExtractor
import android.media.MediaFormat
import android.net.Uri
import android.provider.MediaStore
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.accessibility.enableAccessibilityChecks
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.pb_ffi.BrowserCommand
import uniffi.pb_ffi.LoadErrorKind

/** Videos of every kind, from a page on the real engine to a saved file. */
@RunWith(AndroidJUnit4::class)
class VideoDownloadTest {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val app = instrumentation.targetContext.applicationContext as Application
    private val browser get() = (app as PrivateBrowserApp).browser
    private lateinit var site: LocalSite

    @Before
    fun start() {
        rule.enableAccessibilityChecks()
        site = LocalSite(mapOf("/" to ("text/html" to PAGE)), ::asset, mapOf("/play" to "/clip.mp4"))
        rule.waitUntil(WAIT_MS) { browser.core != null }
        deleteSaved()
    }

    @After
    fun stop() {
        instrumentation.runOnMainSync { browser.dispatch(BrowserCommand.Burn) }
        site.close()
        deleteSaved()
    }

    private fun asset(path: String): Pair<String, ByteArray>? {
        val type = when (path.substringAfterLast('.')) {
            "mp4", "m4s" -> "video/mp4"
            "m3u8" -> "application/vnd.apple.mpegurl"
            "mpd" -> "application/dash+xml"
            else -> "application/octet-stream"
        }
        val bytes = runCatching {
            instrumentation.context.assets.open("video$path").use { it.readBytes() }
        }.getOrNull() ?: return null
        return type to bytes
    }

    @Test
    fun a_file_an_encrypted_stream_and_a_stream_with_separate_sound_are_saved() {
        openPage(private = false)
        rule.onNodeWithContentDescription(app.getString(R.string.menu)).performClick()
        rule.onNodeWithText(app.getString(R.string.videos)).performScrollTo().performClick()
        // The HLS playlist is part of the stream, not a fourth video.
        val names = (1..3).map { app.getString(R.string.video_numbered, it, TITLE) }
        rule.waitUntil(WAIT_MS) {
            names.all { rule.onAllNodes(hasText(it)).fetchSemanticsNodes().size == 1 }
        }
        assertTrue(
            rule.onAllNodes(hasText(app.getString(R.string.video_numbered, 4, TITLE)))
                .fetchSemanticsNodes().isEmpty()
        )
        names.forEachIndexed { i, name ->
            rule.onNodeWithText(name).performScrollTo().performClick()
            rule.waitUntil("download ${i + 1} ends", WAIT_MS) {
                browser.videos.running.isEmpty() && browser.notice != null
            }
            assertEquals("download ${i + 1}", R.string.download_done, browser.notice?.text)
            instrumentation.runOnMainSync { browser.notice = null }
        }
        val saved = saved()
        assertEquals(3, saved.size)
        saved.forEach { (name, uri) ->
            assertTrue(name, name.startsWith(TITLE) && name.endsWith(".mp4"))
            checkPlays(name, uri)
        }
        assertTrue(File(app.cacheDir, "video-parts").listFiles().isNullOrEmpty())
    }

    @Test
    fun a_private_tabs_video_is_saved_too() {
        openPage(private = true)
        val tab = checkNotNull(browser.snapshot.active)
        val offers = kotlinx.coroutines.runBlocking {
            browser.videos.offers(browser.core!!.videos(tab))
        }
        val file = offers.single { it.manifest == null }
        assertTrue(file.video.private())
        instrumentation.runOnMainSync { browser.videos.start(file, 0) }
        rule.waitUntil(WAIT_MS) { browser.videos.running.isEmpty() }
        assertEquals(1, saved().size)
    }

    @Test
    fun a_burn_stops_a_download_and_leaves_nothing_of_it() {
        openPage(private = false)
        val tab = checkNotNull(browser.snapshot.active)
        val offers = kotlinx.coroutines.runBlocking {
            browser.videos.offers(browser.core!!.videos(tab))
        }
        instrumentation.runOnMainSync {
            offers.forEach { browser.videos.start(it, 0) }
        }
        kotlinx.coroutines.runBlocking(kotlinx.coroutines.Dispatchers.Main) {
            browser.videos.cancelAll()
        }
        assertTrue(browser.videos.running.isEmpty())
        assertTrue(saved(unfinished = true).isEmpty())
        assertTrue(File(app.cacheDir, "video-parts").listFiles().isNullOrEmpty())
    }

    @Test
    fun regression_a_file_cut_off_with_the_app_is_removed() {
        app.contentResolver.insert(DOWNLOADS, android.content.ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, "$TITLE.mp4")
            put(MediaStore.Downloads.IS_PENDING, 1)
        })
        assertEquals(1, saved(unfinished = true).size)
        kotlinx.coroutines.runBlocking(kotlinx.coroutines.Dispatchers.Main) {
            browser.videos.cancelAll()
        }
        assertTrue(saved(unfinished = true).isEmpty())
    }

    private fun checkPlays(name: String, uri: Uri) {
        val extractor = MediaExtractor()
        try {
            app.contentResolver.openFileDescriptor(uri, "r")!!.use {
                extractor.setDataSource(it.fileDescriptor)
            }
            val formats = (0 until extractor.trackCount).map(extractor::getTrackFormat)
            val kinds = formats.map { it.getString(MediaFormat.KEY_MIME)!!.substringBefore('/') }
            assertEquals(name, listOf("audio", "video"), kinds.sorted())
            val seconds = formats.maxOf { it.getLong(MediaFormat.KEY_DURATION) } / 1e6
            assertEquals("$name lasts", 3.0, seconds, 0.3)
        } finally {
            extractor.release()
        }
    }

    private fun openPage(private: Boolean) {
        instrumentation.runOnMainSync {
            browser.dispatch(BrowserCommand.OpenTab(site.address + "/", private))
        }
        val tab = { browser.snapshot.tabs.first { it.id == browser.snapshot.active } }
        rule.waitUntil(WAIT_MS) { tab().loadError == LoadErrorKind.HTTPS_UNAVAILABLE }
        rule.onNodeWithText(app.getString(R.string.action_http)).performClick()
        rule.waitUntil("the page reads its videos", WAIT_MS) { tab().title == TITLE }
        rule.waitUntil("the app hears of them", WAIT_MS) {
            browser.core!!.videos(tab().id).size == 4
        }
    }

    private fun saved(unfinished: Boolean = false): List<Pair<String, Uri>> {
        val columns = arrayOf(MediaStore.Downloads._ID, MediaStore.Downloads.DISPLAY_NAME)
        val found = ArrayList<Pair<String, Uri>>()
        val query = android.os.Bundle().apply {
            putString(
                android.content.ContentResolver.QUERY_ARG_SQL_SELECTION,
                "${MediaStore.Downloads.DISPLAY_NAME} LIKE ?",
            )
            putStringArray(
                android.content.ContentResolver.QUERY_ARG_SQL_SELECTION_ARGS, arrayOf("$TITLE%"),
            )
            if (unfinished) putInt(MediaStore.QUERY_ARG_MATCH_PENDING, MediaStore.MATCH_INCLUDE)
        }
        app.contentResolver.query(DOWNLOADS, columns, query, null)?.use {
            while (it.moveToNext()) {
                found += it.getString(1) to Uri.withAppendedPath(DOWNLOADS, it.getLong(0).toString())
            }
        }
        return found
    }

    private fun deleteSaved() = saved().forEach { app.contentResolver.delete(it.second, null, null) }

    private companion object {
        const val WAIT_MS = 60_000L
        const val TITLE = "Holiday clips"
        val DOWNLOADS: Uri = MediaStore.Downloads.EXTERNAL_CONTENT_URI
        val PAGE = """
            <!doctype html><html lang="en"><meta charset="utf-8"><title>loading</title>
            <video src="/play" muted preload="auto" width="160"></video>
            <script>
              Promise.all(["/master.m3u8", "/hls.m3u8", "/dash.mpd"].map((u) => fetch(u)))
                .then(() => { document.title = "$TITLE"; });
            </script>
        """.trimIndent()
    }
}
