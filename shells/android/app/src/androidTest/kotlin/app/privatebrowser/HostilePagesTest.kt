package app.privatebrowser

import android.app.Application
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.accessibility.enableAccessibilityChecks
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.pb_ffi.BrowserCommand
import uniffi.pb_ffi.LoadErrorKind
import uniffi.pb_ffi.TabInfo

/**
 * Pages that attack the app, on the real engine. Each one says in its title
 * how far it got. [DANGEROUS] is on the shipped list and never exists, so
 * nothing here leaves the device.
 */
@RunWith(AndroidJUnit4::class)
class HostilePagesTest {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val app = instrumentation.targetContext.applicationContext as Application
    private val browser get() = (app as PrivateBrowserApp).browser
    private lateinit var site: LocalSite

    @Before
    fun start() {
        rule.enableAccessibilityChecks()
        site = LocalSite(
            mapOf(
                "/leave" to ("text/html" to LEAVE),
                "/schemes" to ("text/html" to SCHEMES),
                "/popups" to ("text/html" to POPUPS),
                "/title" to ("text/html" to TITLE),
                "/frame" to ("text/html" to FRAME),
                "/flood" to ("text/html" to FLOOD),
            ),
            moved = mapOf("/bounce" to DANGEROUS),
        )
        rule.waitUntil(WAIT_MS) { browser.core != null || browser.startFailed }
        assertFalse("the browser must start", browser.startFailed)
    }

    @After
    fun stop() {
        onMain { browser.dispatch(BrowserCommand.Burn) }
        site.close()
    }

    @Test
    fun a_dangerous_address_shows_a_warning_instead_of_the_page() {
        for (private in listOf(false, true)) {
            onMain { browser.dispatch(BrowserCommand.OpenTab(DANGEROUS, private)) }
            val tab = waitForTab { it.loadError == LoadErrorKind.DANGEROUS_SITE }
            assertEquals(DANGEROUS, tab.url)
            rule.onNodeWithText(app.getString(R.string.load_dangerous)).assertIsDisplayed()
            rule.onNodeWithText(app.getString(R.string.action_dangerous)).assertIsDisplayed()
            rule.onNodeWithText(app.getString(R.string.action_close_tab)).performClick()
            rule.waitUntil(WAIT_MS) { browser.snapshot.tabs.none { it.id == tab.id } }
        }
        assertFalse("the list must be in use", browser.shieldsFailed)
    }

    @Test
    fun a_link_to_a_dangerous_site_warns_and_back_returns_to_the_page() {
        open("/leave?$DANGEROUS")
        warnedAndBack("/leave")
    }

    @Test
    fun a_redirect_to_a_dangerous_site_warns_too() {
        open("/leave?/bounce")
        waitForTab { it.loadError == LoadErrorKind.DANGEROUS_SITE }
        assertTrue("/bounce" in site.requested)
        warnedAndBack("/leave")
    }

    @Test
    fun a_dangerous_site_does_not_load_inside_another_page() = frameIsRefused(DANGEROUS)

    @Test
    fun a_frame_that_redirects_to_a_dangerous_site_is_refused_too() {
        frameIsRefused("/bounce")
        assertTrue("/bounce" in site.requested)
    }

    @Test
    fun a_page_cannot_open_the_phones_files_or_the_apps_own_pages() {
        open("/schemes")
        val tab = waitForTab { it.title == "tried all" }
        assertTrue("shows ${tab.url}", tab.url.orEmpty().startsWith(site.address))
        val page = onMainGet { browser.engine.pageUrl(tab.id) }
        assertTrue("is on $page", page.orEmpty().startsWith(site.address))
        assertEquals("no tab was opened", 1, browser.snapshot.tabs.size)
        rule.onNodeWithText(app.getString(R.string.other_app_title)).assertDoesNotExist()
    }

    @Test
    fun a_page_cannot_open_tabs_without_a_touch() {
        open("/popups")
        waitForTab { it.title == "opened 0" }
        assertEquals(1, browser.snapshot.tabs.size)
    }

    @Test
    fun a_title_cannot_hide_text_or_fill_memory() {
        open("/title")
        val title = waitForTab { it.title?.startsWith("Bank") == true }.title.orEmpty()
        assertTrue("${title.length} characters", title.length <= 512)
        assertFalse(title.any { it in '\u202A'..'\u202E' || it.isISOControl() })
    }

    @Test
    fun a_page_that_floods_the_app_with_changes_cannot_freeze_it() {
        open("/flood")
        waitForTab { it.title?.startsWith("flood") == true }
        // A new tab opens while the page keeps going.
        onMain { browser.dispatch(BrowserCommand.OpenTab(null, false)) }
        rule.onNodeWithText(app.getString(R.string.address_hint)).assertIsDisplayed()
    }

    private fun frameIsRefused(target: String) {
        open("/frame?$target")
        waitForTab { it.title == "framed" }
        assertEquals(null, tab()?.loadError)
        // Counted as blocked: a name that does not exist would fail too.
        waitForTab { it.blockedCount > 0u }
    }

    private fun warnedAndBack(path: String) {
        val warned = waitForTab { it.loadError == LoadErrorKind.DANGEROUS_SITE }
        assertEquals(DANGEROUS, warned.url)
        rule.onNodeWithText(app.getString(R.string.action_back)).performClick()
        val back = waitForTab { it.loadError == null }
        assertEquals(warned.id, back.id)
        assertTrue("shows ${back.url}", back.url.orEmpty().startsWith(site.address + path))
        rule.onNodeWithText(app.getString(R.string.load_dangerous)).assertDoesNotExist()
        // Not only its address: a page that is gone says nothing any more.
        val seen = back.title
        waitForTab { it.title != seen && it.title?.startsWith("still here") == true }
        val page = onMainGet { browser.engine.pageUrl(back.id) }
        assertTrue("is on $page", page.orEmpty().startsWith(site.address + path))
    }

    /** Open a page of the site; it has no HTTPS, so by a tap. Once a test: the app remembers the tap. */
    private fun open(path: String) {
        onMain { browser.dispatch(BrowserCommand.OpenTab(site.address + path, false)) }
        waitForTab { it.loadError == LoadErrorKind.HTTPS_UNAVAILABLE }
        rule.onNodeWithText(app.getString(R.string.action_http)).performClick()
    }

    private fun tab() = browser.snapshot.tabs.firstOrNull { it.id == browser.snapshot.active }

    private fun waitForTab(done: (TabInfo) -> Boolean): TabInfo {
        try {
            rule.waitUntil(WAIT_MS) { tab()?.let(done) == true }
        } catch (e: androidx.compose.ui.test.ComposeTimeoutException) {
            val t = tab()
            throw AssertionError(
                "tab: title=${t?.title?.take(80)} url=${t?.url} error=${t?.loadError} " +
                    "loading=${t?.loading} requested=${site.requested}", e,
            )
        }
        return checkNotNull(tab())
    }

    private fun onMain(block: () -> Unit) = instrumentation.runOnMainSync(block)

    private fun <T> onMainGet(block: () -> T): T {
        var result: T? = null
        onMain { result = block() }
        @Suppress("UNCHECKED_CAST")
        return result as T
    }

    private companion object {
        const val WAIT_MS = 60_000L

        /** `TEST_SITE` in tools/lists/dangerous.py. */
        const val DANGEROUS = "https://login.dangerous-site.test/account"

        /**
         * Goes where its query says once it is on screen, and keeps saying
         * in its title that it is still there.
         */
        val LEAVE = """
            <!doctype html><meta charset="utf-8"><title>leave</title><p>Hello</p>
            <script>
              addEventListener("load", () => setTimeout(() => {
                location.href = location.search.slice(1);
                let n = 0;
                setInterval(() => { document.title = "still here " + n++; }, 300);
              }, 500));
            </script>
        """.trimIndent()

        val FRAME = """
            <!doctype html><meta charset="utf-8"><title>loading</title>
            <body><script>
              const frame = document.createElement("iframe");
              frame.src = location.search.slice(1);
              document.body.append(frame);
              setTimeout(() => { document.title = "framed"; }, 2000);
            </script>
        """.trimIndent()

        val SCHEMES = """
            <!doctype html><meta charset="utf-8"><title>schemes</title><p>Hello</p>
            <script>
              const targets = [
                "file:///data/data/app.privatebrowser/", "file:///sdcard/",
                "content://media/external/images", "resource://android/assets/dangerous-sites.bin",
                "about:config", "chrome://geckoview/content/", "view-source:" + location.href,
                "data:text/html,<title>owned</title>", "jar:file:///x!/y",
                "intent://x#Intent;scheme=tel;end", "tel:123", "sms:123", "market://details?id=x",
              ];
              const next = () => {
                const target = targets.shift();
                if (!target) { document.title = "tried all"; return; }
                try { location.href = target; } catch {}
                setTimeout(next, 200);
              };
              addEventListener("load", () => setTimeout(next, 500));
            </script>
        """.trimIndent()

        val POPUPS = """
            <!doctype html><meta charset="utf-8"><title>popups</title>
            <a id="a" href="/title" target="_blank">x</a>
            <script>
              addEventListener("load", () => setTimeout(() => {
                let opened = 0;
                for (let i = 0; i < 20; i++) if (window.open("/title?" + i)) opened++;
                document.getElementById("a").click();
                setTimeout(() => { document.title = "opened " + opened; }, 2000);
              }, 500));
            </script>
        """.trimIndent()

        val TITLE = """
            <!doctype html><meta charset="utf-8"><title>title</title>
            <script>
              document.title = "Bank\u202E\u0007 " + "x".repeat(5000000);
            </script>
        """.trimIndent()

        val FLOOD = """
            <!doctype html><meta charset="utf-8"><title>start</title>
            <script>
              let n = 0;
              setInterval(() => {
                for (let i = 0; i < 50; i++) {
                  document.title = "flood " + n++;
                  try { history.replaceState(null, "", "#" + n); } catch {}
                }
              }, 1);
            </script>
        """.trimIndent()
    }
}
