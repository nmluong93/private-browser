package app.privatebrowser

import android.app.Application
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.pb_ffi.BrowserCommand
import uniffi.pb_ffi.LoadErrorKind

/** Temporary: what plays and what does not. */
@RunWith(AndroidJUnit4::class)
class VideoDiagnosis {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val app = instrumentation.targetContext.applicationContext as Application
    private val browser get() = (app as PrivateBrowserApp).browser

    @Test
    fun matrix() {
        val types = mapOf("mp4" to "video/mp4", "webm" to "video/webm",
            "m3u8" to "application/vnd.apple.mpegurl", "ts" to "video/mp2t")
        val site = LocalSite(mapOf("/" to ("text/html" to PAGE))) { path ->
            types[path.substringAfterLast('.')]?.let { type ->
                type to instrumentation.context.assets.open("media$path").use { it.readBytes() }
            }
        }
        rule.waitUntil(60_000) { browser.core != null }
        instrumentation.runOnMainSync { browser.dispatch(BrowserCommand.OpenTab(site.address + "/", false)) }
        val tab = { browser.snapshot.tabs.first { it.id == browser.snapshot.active } }
        rule.waitUntil(60_000) { tab().loadError == LoadErrorKind.HTTPS_UNAVAILABLE }
        rule.onNodeWithText(app.getString(R.string.action_http)).performClick()
        runCatching { rule.waitUntil(100_000) { tab().title?.startsWith("done") == true } }
        assertTrue("RESULT ${tab().title} REQ ${site.requested} blocked=${tab().blockedCount}", false)
    }

    private companion object {
        val PAGE = """
            <!doctype html><meta charset="utf-8"><title>loading</title>
            <video id=v muted controls playsinline style="width:160px"></video>
            <script>
              const v = document.getElementById("v"), out = [];
              const can = (t) => v.canPlayType(t) + "/" + (window.MediaSource ? MediaSource.isTypeSupported(t) : "noMSE");
              for (const t of ['video/mp4; codecs="avc1.42E01E, mp4a.40.2"', 'video/mp4; codecs="avc1.640028"',
                'video/mp4; codecs="hvc1.1.6.L93.B0"', 'video/mp4; codecs="av01.0.04M.08"', 'video/webm; codecs="vp9,opus"',
                'video/webm; codecs="vp8"', 'application/vnd.apple.mpegurl', 'application/x-mpegURL'])
                out.push(t.replace("video/", "") + "=" + can(t));
              const one = (src) => new Promise((ok) => {
                const end = (s) => { v.onplaying = v.onerror = null; clearTimeout(t); ok(out.push(src.slice(-40) + ":" + s + " w" + v.videoWidth)); };
                const t = setTimeout(() => end("timeout rs" + v.readyState + " ns" + v.networkState), 12000);
                v.onplaying = () => end("PLAYS");
                v.onerror = () => end("ERR" + v.error.code + " " + v.error.message + " ns" + v.networkState);
                v.src = src; v.play().catch((e) => out.push(e.name));
              });
              (async () => {
                for (const s of ["/clip.mp4", "/frag.mp4", "/clip.webm", "/hevc.mp4", "/clip.m3u8",
                  "https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8",
                  "https://www.w3schools.com/html/mov_bbb.mp4"]) await one(s);
                document.title = "done " + out.join(" | ");
              })();
            </script>
        """.trimIndent()
    }
}
