package app.privatebrowser

import android.app.Application
import android.content.ContentResolver
import android.content.ContentValues
import android.os.Bundle
import android.provider.MediaStore
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.io.InputStream
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.mozilla.geckoview.WebResponse
import uniffi.pb_ffi.BrowserCommand
import uniffi.pb_ffi.LoadErrorKind

/**
 * Searches every file the app can write for what a page left behind: its
 * address, text, cookie and stored data. Each page carries a mark of its own.
 * Gecko is of no use after this test, so it runs in a process of its own
 * (scripts/android-device-tests.sh).
 */
@RunWith(AndroidJUnit4::class)
class TracesTest {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val app = instrumentation.targetContext.applicationContext as Application
    private val browser get() = (app as PrivateBrowserApp).browser
    private val normal = mark()
    private val private = mark()
    private lateinit var site: LocalSite

    @Before
    fun start() {
        site = LocalSite(
            listOf(normal, private).associate { "/$it" to ("text/html" to page(it)) },
            // A page that may be cached, so that the cache is searched too.
            caching = "max-age=3600",
        )
        rule.waitUntil(WAIT_MS) { browser.core != null || browser.startFailed }
    }

    @After
    fun stop() {
        instrumentation.runOnMainSync { browser.dispatch(BrowserCommand.Burn) }
        site.close()
    }

    @Test
    fun a_private_page_leaves_no_trace_and_burn_leaves_none_of_any_page() {
        visit(private, true)
        instrumentation.runOnMainSync {
            browser.dispatch(BrowserCommand.CloseAllPrivateTabs)
        }
        visit(normal, false)
        instrumentation.runOnMainSync { browser.onBackground() }
        // The normal page must turn up: this shows that the search works
        // and that the engine has written its files by now.
        val kept = waitForFiles { "cookies" in it && "cache2" in it && "storage" in it }
        for (kind in listOf("cookies", "cache2", "storage")) {
            assertTrue("the search must find $kind, found: $kept", kept.any { kind in it })
        }
        assertEquals("a private page left traces", emptyList<String>(), filesWith(private))

        val restarts = AtomicInteger()
        val download = StalledDownload()
        instrumentation.runOnMainSync {
            browser.endProcess = { restarts.incrementAndGet() }
            browser.page.download(Ask.Download("$normal.bin", download.response))
        }
        rule.waitUntil(WAIT_MS) { unfinished("$normal.bin") == 1 }
        leaveUnfinished("$normal.mp4")
        assertEquals("the search must find it", 1, unfinished("$normal.mp4"))
        instrumentation.runOnMainSync {
            browser.burn()
            browser.openLink(LINK)
        }
        rule.waitUntil(WAIT_MS) { restarts.get() > 0 }
        // Closing the app while a download is being stopped must not bring
        // the old tabs and history back.
        assertEquals("Burn was on record before the wait", true, download.burnPending)
        assertEquals("Burn left part of a download", 0, unfinished("$normal.bin"))
        assertEquals("Burn left part of a video", 0, unfinished("$normal.mp4"))
        assertEquals("a link that arrived meanwhile is kept", LINK, browser.pendingLink)
        assertEquals("Burn left traces", emptyList<String>(), filesWith(normal))
        assertEquals("a private page left traces", emptyList<String>(), filesWith(private))
    }

    /** A download that sends nothing and does not even end when closed. */
    private inner class StalledDownload : InputStream() {
        @Volatile
        var burnPending: Boolean? = null
        val response = WebResponse.Builder("https://example.test/").body(this).build()

        override fun read(): Int {
            CountDownLatch(1).await()
            return -1
        }

        override fun close() {
            burnPending = runBlocking { browser.withData { it.burnPending() } }
        }
    }

    /** What a video download leaves when it is cut off. */
    private fun leaveUnfinished(name: String) {
        val values = ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, name)
            put(MediaStore.Downloads.IS_PENDING, 1)
        }
        checkNotNull(app.contentResolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values))
    }

    private fun unfinished(name: String): Int {
        val pending = Bundle().apply {
            putString(ContentResolver.QUERY_ARG_SQL_SELECTION, "_display_name = ?")
            putStringArray(ContentResolver.QUERY_ARG_SQL_SELECTION_ARGS, arrayOf(name))
            putInt(MediaStore.QUERY_ARG_MATCH_PENDING, MediaStore.MATCH_INCLUDE)
        }
        return app.contentResolver
            .query(MediaStore.Downloads.EXTERNAL_CONTENT_URI, null, pending, null)!!
            .use { it.count }
    }

    private fun visit(mark: String, private: Boolean) {
        instrumentation.runOnMainSync {
            browser.dispatch(BrowserCommand.OpenTab("${site.address}/$mark", private))
        }
        waitForTab { it.loadError == LoadErrorKind.HTTPS_UNAVAILABLE }
        rule.onNodeWithText(app.getString(R.string.action_http)).performClick()
        waitForTab { it.title == "stored $mark" }
    }

    private fun waitForTab(done: (uniffi.pb_ffi.TabInfo) -> Boolean) = rule.waitUntil(WAIT_MS) {
        browser.snapshot.tabs.firstOrNull { it.id == browser.snapshot.active }?.let(done) == true
    }

    /** Wait until the files with the normal page's mark are as wanted. */
    private fun waitForFiles(done: (String) -> Boolean): List<String> {
        val end = System.nanoTime() + FLUSH_MS * 1_000_000
        while (true) {
            val files = filesWith(normal)
            if (done(files.joinToString(" ")) || System.nanoTime() > end) return files
            Thread.sleep(1_000)
        }
    }

    /** Files whose name or content holds [mark], as UTF-8 or UTF-16. */
    private fun filesWith(mark: String): List<String> {
        val wanted = listOf(mark.toByteArray(), mark.toByteArray(Charsets.UTF_16LE))
        val folders = listOfNotNull(
            app.dataDir, app.createDeviceProtectedStorageContext().dataDir,
        ) + app.externalCacheDirs.filterNotNull() + app.getExternalFilesDirs(null).filterNotNull()
        return folders.flatMap { folder ->
            folder.walkTopDown().filter { file ->
                mark in file.path || file.isFile && wanted.any { file.holds(it) }
            }.map { "${folder.name}/${it.relativeTo(folder).path}" }
        }.map { it.replace(mark, "MARK") }.distinct()
    }

    // The files are small here, and one that vanishes meanwhile is no trace.
    private fun File.holds(wanted: ByteArray): Boolean {
        val bytes = runCatching { readBytes() }.getOrNull() ?: return false
        return (0..bytes.size - wanted.size).any { at ->
            wanted.indices.all { bytes[at + it] == wanted[it] }
        }
    }

    private companion object {
        const val WAIT_MS = 60_000L
        const val LINK = "https://example.test/later"

        /** Gecko writes cookies and its cache a while after the page. */
        const val FLUSH_MS = 60_000L

        fun mark() = "mark" + UUID.randomUUID().toString().replace("-", "")

        fun page(mark: String) = """
            <!doctype html><meta charset="utf-8"><title>loading</title><p>$mark</p>
            <script>
              document.cookie = "c=$mark; max-age=86400; path=/";
              localStorage.setItem("$mark", "$mark");
              const open = indexedDB.open("$mark");
              open.onupgradeneeded = () => open.result.createObjectStore("s");
              open.onsuccess = () => {
                const t = open.result.transaction("s", "readwrite");
                t.objectStore("s").put("$mark", "$mark");
                t.oncomplete = () => { document.title = "stored $mark"; };
              };
              open.onerror = () => { document.title = "stored $mark"; };
            </script>
        """.trimIndent()
    }
}
