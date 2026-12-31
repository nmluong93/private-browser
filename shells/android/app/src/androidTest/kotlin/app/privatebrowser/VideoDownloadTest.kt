package app.privatebrowser

import android.app.Application
import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.net.Uri
import android.provider.MediaStore
import androidx.compose.ui.test.hasContentDescription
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
        site = LocalSite(PAGES, ::asset, mapOf("/play" to "/clip.mp4"))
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
        val missing = saved.map { (name, uri) ->
            assertTrue(name, name.startsWith(TITLE) && name.endsWith(".mp4"))
            checkPlays(name, uri)
        }
        // Android's reader of transport streams never hands out the picture
        // stored last, which is shown second to last. Nothing else is lost.
        assertEquals(
            "missing pictures", listOf(listOf(PICTURES - 2)), missing.filter { it.isNotEmpty() },
        )
        assertTrue(File(app.cacheDir, "video-parts").listFiles().isNullOrEmpty())
    }

    /** Two files on the page, and in a frame a stream that a script plays. */
    @Test
    fun the_button_on_a_video_saves_that_one() {
        // Two streams: the player's own, and one that lasts longer.
        openPage(private = false, path = "/several", videos = 4)
        val buttons = (1..3).map {
            hasContentDescription(app.getString(R.string.video_this_numbered, it))
        }
        rule.waitUntil("each video has its button", WAIT_MS) {
            buttons.all { rule.onAllNodes(it).fetchSemanticsNodes().size == 1 }
        }
        // Before that, the app asks which of the two streams it is.
        rule.waitUntil("the stream's length is known", WAIT_MS) {
            browser.players.of(checkNotNull(browser.snapshot.active)).any {
                it.url.startsWith("blob:") && it.durationMs in 2_700uL..3_300uL
            }
        }
        val places = buttons.map { rule.onNode(it).fetchSemanticsNode().boundsInRoot }
        // As the page has them: 130 apart, in a view as wide as the page.
        val scale = rule.density.density
        assertEquals(130 * scale, places[1].top - places[0].top, 3 * scale)
        assertEquals(140 * scale, places[2].top - places[1].top, 3 * scale)
        assertEquals(20 * scale, places[2].left - places[0].left, 3 * scale)

        // The second file, which is the shorter one, then the stream.
        for ((i, seconds) in listOf(1 to 2.0, 2 to 3.0)) {
            deleteSaved()
            instrumentation.runOnMainSync { browser.notice = null }
            rule.onNode(buttons[i]).performClick()
            rule.waitUntil("download $i ends", WAIT_MS) {
                browser.videos.running.isEmpty() && browser.notice?.text == R.string.download_done
            }
            val (name, uri) = saved().single()
            assertEquals(name, seconds, lengthOf(uri), 0.3)
        }
        assertTrue("the other stream's pieces", site.requested.none { "other" in it && "mpd" !in it })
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
        assertTrue("named after a private page", saved(unfinished = true).isEmpty())
        val (name, uri) = saved(name = app.getString(R.string.video_unnamed)).single()
        assertEquals(emptyList<Int>(), checkPlays(name, uri))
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

    private fun lengthOf(uri: Uri): Double {
        val extractor = MediaExtractor()
        try {
            app.contentResolver.openFileDescriptor(uri, "r")!!.use {
                extractor.setDataSource(it.fileDescriptor)
            }
            return (0 until extractor.trackCount).map(extractor::getTrackFormat)
                .maxOf { it.getLong(MediaFormat.KEY_DURATION) } / 1e6
        } finally {
            extractor.release()
        }
    }

    /** Returns which pictures are missing. */
    private fun checkPlays(name: String, uri: Uri): List<Int> {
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
            return formats.flatMapIndexed { track, format ->
                checkDecodes(name, extractor, track, format)
            }
        } finally {
            extractor.release()
        }
    }

    /**
     * Android's own decoder must get all sound out of it. Returns which
     * pictures do not come out.
     */
    private fun checkDecodes(
        name: String, extractor: MediaExtractor, track: Int, format: MediaFormat,
    ): List<Int> {
        val mime = format.getString(MediaFormat.KEY_MIME)!!
        val codec = MediaCodec.createDecoderByType(mime)
        val shown = ArrayList<Long>()
        var soundBytes = 0L
        try {
            codec.configure(format, null, null, 0)
            codec.start()
            extractor.selectTrack(track)
            val info = MediaCodec.BufferInfo()
            var fed = false
            val end = System.nanoTime() + WAIT_MS * 1_000_000
            while (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM == 0) {
                assertTrue("$name $mime decodes in time", System.nanoTime() < end)
                val input = if (fed) -1 else codec.dequeueInputBuffer(10_000)
                if (input >= 0) {
                    val size = extractor.readSampleData(codec.getInputBuffer(input)!!, 0)
                    fed = size < 0
                    codec.queueInputBuffer(
                        input, 0, maxOf(size, 0), maxOf(extractor.sampleTime, 0),
                        if (fed) MediaCodec.BUFFER_FLAG_END_OF_STREAM else 0,
                    )
                    extractor.advance()
                }
                val output = codec.dequeueOutputBuffer(info, 10_000)
                if (output < 0) continue
                if (info.size > 0) shown += info.presentationTimeUs
                soundBytes += info.size
                codec.releaseOutputBuffer(output, false)
            }
            if (mime.startsWith("video/")) {
                val first = shown.min()
                val numbers = shown.map { Math.round((it - first) * PER_SECOND / 1e6).toInt() }
                assertEquals("$name repeats pictures", numbers.distinct().size, numbers.size)
                return (0 until PICTURES) - numbers.toSet()
            } else {
                val out = codec.outputFormat
                val perSecond = 2.0 * out.getInteger(MediaFormat.KEY_SAMPLE_RATE) *
                    out.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
                assertEquals("$name sound", 3.0, soundBytes / perSecond, 0.3)
                return emptyList()
            }
        } finally {
            extractor.unselectTrack(track)
            extractor.seekTo(0, MediaExtractor.SEEK_TO_CLOSEST_SYNC)
            codec.release()
        }
    }

    private fun openPage(private: Boolean, path: String = "/", videos: Int = 4) {
        instrumentation.runOnMainSync {
            browser.dispatch(BrowserCommand.OpenTab(site.address + path, private))
        }
        val tab = { browser.snapshot.tabs.first { it.id == browser.snapshot.active } }
        rule.waitUntil(WAIT_MS) { tab().loadError == LoadErrorKind.HTTPS_UNAVAILABLE }
        rule.onNodeWithText(app.getString(R.string.action_http)).performClick()
        rule.waitUntil("the page reads its videos", WAIT_MS) { tab().title == TITLE }
        rule.waitUntil("the app hears of them", WAIT_MS) {
            browser.core!!.videos(tab().id).size == videos
        }
    }

    private fun saved(
        unfinished: Boolean = false,
        name: String = TITLE,
    ): List<Pair<String, Uri>> {
        val columns = arrayOf(MediaStore.Downloads._ID, MediaStore.Downloads.DISPLAY_NAME)
        val found = ArrayList<Pair<String, Uri>>()
        val query = android.os.Bundle().apply {
            putString(
                android.content.ContentResolver.QUERY_ARG_SQL_SELECTION,
                "${MediaStore.Downloads.DISPLAY_NAME} LIKE ?",
            )
            putStringArray(
                android.content.ContentResolver.QUERY_ARG_SQL_SELECTION_ARGS, arrayOf("$name%"),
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

    private fun deleteSaved() = (saved() + saved(name = app.getString(R.string.video_unnamed))).forEach { app.contentResolver.delete(it.second, null, null) }

    private companion object {
        const val WAIT_MS = 60_000L
        const val TITLE = "Holiday clips"
        const val PICTURES = 45
        const val PER_SECOND = 15
        val DOWNLOADS: Uri = MediaStore.Downloads.EXTERNAL_CONTENT_URI
        val PAGE = """
            <!doctype html><html lang="en"><meta charset="utf-8"><title>loading</title>
            <video src="/play" muted preload="auto" width="160"></video>
            <script>
              Promise.all(["/master.m3u8", "/hls.m3u8", "/dash.mpd"].map((u) => fetch(u)))
                .then(() => { document.title = "$TITLE"; });
            </script>
        """.trimIndent()
        val SEVERAL = """
            <!doctype html><html lang="en"><meta charset="utf-8"><title>loading</title>
            <meta name="viewport" content="width=device-width">
            <style>body { margin: 0 } video, iframe { display: block; margin: 0 0 10px; border: 0 }</style>
            <video src="/clip.mp4" muted preload="auto" style="width: 200px; height: 120px"></video>
            <video src="/short.mp4" muted preload="auto" style="width: 200px; height: 120px"></video>
            <iframe src="/player" style="width: 240px; height: 140px"></iframe>
            <script>
              addEventListener("message", () => { document.title = "$TITLE"; });
            </script>
        """.trimIndent()

        /** Plays the pictures of the DASH stream as streaming sites do. */
        val PLAYER = """
            <!doctype html><html lang="en"><meta charset="utf-8"><title>player</title>
            <style>body { margin: 0 }</style>
            <video muted style="margin: 10px 20px; width: 200px; height: 120px"></video>
            <script>
              const source = new MediaSource();
              document.querySelector("video").src = URL.createObjectURL(source);
              source.addEventListener("sourceopen", async () => {
                await fetch("/dash.mpd");
                await fetch("/other.mpd");
                const buffer = source.addSourceBuffer('video/mp4; codecs="avc1.4d400a"');
                for (const part of ["dash0.mp4", "dash0-1.m4s", "dash0-2.m4s", "dash0-3.m4s"]) {
                  buffer.appendBuffer(await (await fetch("/" + part)).arrayBuffer());
                  await new Promise((done) => { buffer.onupdateend = done; });
                }
                source.endOfStream();
                parent.postMessage("ready", "*");
              }, { once: true });
            </script>
        """.trimIndent()
        val OTHER = """
            <MPD type="static" mediaPresentationDuration="PT60S"><Period><AdaptationSet
            mimeType="video/mp4"><Representation id="0" codecs="avc1.4d400a"><SegmentTemplate
            media="other-${'$'}Number${'$'}.m4s" duration="10"/></Representation></AdaptationSet>
            </Period></MPD>
        """.trimIndent()
        val PAGES = mapOf(
            "/" to ("text/html" to PAGE),
            "/several" to ("text/html" to SEVERAL),
            "/player" to ("text/html" to PLAYER),
            "/other.mpd" to ("application/dash+xml" to OTHER),
        )
    }
}
