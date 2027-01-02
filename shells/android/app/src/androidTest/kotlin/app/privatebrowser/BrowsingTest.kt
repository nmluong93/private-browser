package app.privatebrowser

import android.app.Application
import android.view.View
import android.view.ViewGroup
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.accessibility.enableAccessibilityChecks
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.pressKey
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.net.InetAddress
import java.net.ServerSocket
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.mozilla.geckoview.GeckoView
import uniffi.pb_ffi.BrowserCommand
import uniffi.pb_ffi.LoadErrorKind
import uniffi.pb_ffi.TabInfo
import uniffi.pb_ffi.ThemeKind

/** The whole app on the real engine, against a site on the device. */
@RunWith(AndroidJUnit4::class)
class BrowsingTest {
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
                "/" to ("text/html" to PAGE),
                "/stay" to ("text/html" to STAY),
                "/long" to ("text/html" to LONG),
                "/no-pull" to ("text/html" to NO_PULL),
                "/links" to ("text/html" to LINKS),
                "/window" to ("text/html" to AD_WINDOW),
                "/hijack" to ("text/html" to HIJACK),
                "/close" to ("text/html" to close("location.href = '$OTHER_SITE/'")),
                "/close-detour" to ("text/html" to close("location.href = '/go'")),
                "/field" to ("text/html" to FIELD),
                "/away" to ("text/html" to AWAY),
                "/leave" to ("text/html" to LEAVE),
                "/good.js" to ("text/javascript" to "window.good = true;"),
                "/ad-scroll.js" to ("text/javascript" to "window.ad = true;"),
            ),
            moved = mapOf("/go" to "$OTHER_SITE/"),
        )
        rule.waitUntil(START_MS) { browser.core != null || browser.startFailed }
        assertFalse("the browser must start", browser.startFailed)
    }

    @After
    fun stop() {
        onMain { browser.dispatch(BrowserCommand.Burn) }
        site.close()
    }

    @Test
    fun a_page_loads_with_its_ads_blocked_and_hidden() {
        open(private = false)
        val tab = waitForTab { it.title?.startsWith("done") == true }
        assertEquals("the ad box is hidden, the page's script ran", "done none true false", tab.title)
        assertTrue("/good.js" in site.requested)
        assertFalse("the ad must never be requested", "/ad-scroll.js" in site.requested)
        assertTrue("blocked requests are counted", waitForTab { it.blockedCount > 0u }.blockedCount > 0u)
        assertTrue(site.headers.any { it.equals("Sec-GPC: 1", ignoreCase = true) })
        rule.waitUntil(LOAD_MS) { history().any { it.startsWith(site.address) } }
    }

    /**
     * `scripts/android-device-tests.sh` runs this once more after a restart:
     * Gecko then starts the extension only when the first tab opens.
     */
    @Test
    fun regression_ads_are_blocked_after_a_long_look_at_the_start_page() {
        // Changing the lists meanwhile must not let pages go ahead either.
        onMain {
            val policy = checkNotNull(browser.core).policy()
            browser.setPolicy(policy.copy(hideCookieBanners = !policy.hideCookieBanners))
            browser.setPolicy(policy)
        }
        Thread.sleep(QUIET_MS)
        open(private = false)
        val tab = waitForTab { it.title?.startsWith("done") == true }
        assertEquals("done none true false", tab.title)
        assertFalse("the shield must be on", browser.shieldsFailed)
    }

    @Test
    fun an_ad_popup_is_refused_and_can_be_opened_anyway() {
        open(private = false)
        waitForTab { it.title?.startsWith("done") == true }
        val tabs = browser.snapshot.tabs.size
        tapPage()
        rule.waitUntil(LOAD_MS) { browser.notice?.refused != null }
        assertEquals("$tabs tabs before", tabs, browser.snapshot.tabs.size)
        assertFalse(site.requested.any { it.startsWith("/ad_pop.php") })
        val refused = checkNotNull(browser.notice?.refused)
        assertEquals("${site.address}/ad_pop.php?z=1", refused.url)
        onMain { browser.dispatch(refused) }
        rule.waitUntil(LOAD_MS) { browser.snapshot.tabs.size == tabs + 1 }
    }

    @Test
    fun a_new_tab_that_is_no_ad_still_opens() {
        open(private = false)
        waitForTab { it.title?.startsWith("done") == true }
        val tabs = browser.snapshot.tabs.size
        val session = checkNotNull(browser.engine.session(checkNotNull(browser.snapshot.active)))
        onMain { session.loadUri("${site.address}/links") }
        waitForTab { it.title == "links" && !it.loading }
        tapPage()
        // On failure the title tells a lost tap from a lost tab.
        waitForTab { browser.snapshot.tabs.size == tabs + 1 }
        assertEquals(null, browser.notice?.refused)
    }

    @Test
    fun regression_an_empty_ad_window_over_the_page_goes_away() {
        open(private = false, path = "/window")
        waitForTab { it.title == "window none" }
    }

    @Test
    fun regression_a_tap_on_the_page_opens_no_other_site() {
        refusesTap("/hijack")
    }

    @Test
    fun regression_a_close_button_does_not_lead_to_the_ad() {
        refusesTap("/close")
    }

    @Test
    fun a_link_to_another_site_opens_in_a_new_tab() {
        open(private = false, path = "/away")
        waitForTab { it.title == "away" && !it.loading }
        val tabs = browser.snapshot.tabs.size
        tapPage()
        rule.waitUntil(LOAD_MS) { browser.snapshot.tabs.size == tabs + 1 }
        assertEquals(null, browser.notice?.refused)
    }

    /** The page's own address, which leads on to the ad. */
    @Test
    fun regression_a_close_button_does_not_lead_to_the_ad_by_a_detour() {
        refusesTap("/close-detour")
    }

    @Test
    fun a_close_button_may_go_back_to_another_site() {
        val pages = mapOf("/" to ("text/html" to close("history.back()")))
        LocalSite(pages, host = "127.0.0.3").use { other ->
            open(private = false)
            val tab = waitForTab { it.title?.startsWith("done") == true && !it.loading }
            onMain { browser.dispatch(BrowserCommand.Navigate(tab.id, other.address)) }
            waitForTab { it.loadError == LoadErrorKind.HTTPS_UNAVAILABLE }
            rule.onNodeWithText(app.getString(R.string.action_http)).performClick()
            waitForTab { it.title == "/" && !it.loading }
            tapPage()
            waitForTab { it.url.orEmpty().startsWith(site.address) }
            assertEquals(null, browser.notice?.refused)
        }
    }

    private fun refusesTap(path: String) {
        open(private = false, path = path)
        waitForTab { it.title == path && !it.loading }
        val tabs = browser.snapshot.tabs.size
        // Several times: the tap and the load it causes reach the app on
        // different ways, and either may win.
        repeat(5) {
            onMain { browser.notice = null }
            // The first page of a run may take long to be on screen.
            waitForTab {
                if (browser.notice?.refused == null) tapPage()
                browser.notice?.refused != null
            }
            assertEquals("$OTHER_SITE/", browser.notice?.refused?.url)
            Thread.sleep(500) // time for a wrong load to start
            assertEquals(tabs, browser.snapshot.tabs.size)
            waitForTab { it.url == site.address + path && it.title == path && !it.loading }
        }
    }

    @Test
    fun a_private_page_is_not_in_history() {
        open(private = true)
        waitForTab { it.private && it.title?.startsWith("done") == true }
        Thread.sleep(500) // time for a wrong write to happen
        assertTrue(history().none { it.startsWith(site.address) })
    }

    @Test
    fun the_address_bar_opens_what_was_typed() {
        val text = app.getString(R.string.address_hint)
        rule.onNodeWithText(text).performClick()
        rule.onNode(hasSetTextAction()).performTextInput(site.address)
        rule.onNode(hasSetTextAction()).performImeAction()
        waitForTab { it.loadError == LoadErrorKind.HTTPS_UNAVAILABLE }
        rule.onNodeWithText(app.getString(R.string.load_https)).assertIsDisplayed()
    }

    @Test
    fun typing_the_start_of_an_open_site_completes_it_and_deleting_refuses() {
        openInNewTab("https://known-site.test/")
        openInNewTab(null)
        rule.onNodeWithText(app.getString(R.string.address_hint)).performClick()
        val field = rule.onNode(hasSetTextAction())
        field.performTextInput("know")
        waitForText("known-site.test/")
        field.performKeyInput { pressKey(Key.Backspace) }
        waitForText("know")
        // What the field shows is what opens: now a search, not the site.
        rule.waitUntil(LOAD_MS) {
            rule.onAllNodes(hasText("know") and hasClickAction() and !hasSetTextAction())
                .fetchSemanticsNodes().size == 1
        }
    }

    @Test
    fun regression_a_link_from_another_app_closes_a_private_address_screen() {
        openInNewTab(null, private = true)
        rule.onNodeWithText(app.getString(R.string.address_hint_private)).performClick()
        rule.onNode(hasSetTextAction()).performTextInput("secret")
        onMain { browser.openLink("https://known-site.test/") }
        rule.waitUntil(LOAD_MS) { !screenIsHidden() }
        rule.waitUntil(LOAD_MS) {
            rule.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().isEmpty()
        }
        rule.onNodeWithText("known-site.test").assertIsDisplayed()
        assertTrue(rule.onAllNodes(hasText("secret")).fetchSemanticsNodes().isEmpty())
    }

    @Test
    fun the_page_keeps_its_place_and_size_under_the_address_screen() {
        open(private = false)
        waitForTab { it.title?.startsWith("done") == true }
        val before = checkNotNull(pageView())
        val height = before.height
        rule.onNodeWithText(site.address.removePrefix("http://")).performClick()
        rule.onNode(hasSetTextAction()).performTextInput("a")
        rule.waitForIdle()
        assertTrue("the page view is the same one", pageView() === before)
        onMain { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitUntil(LOAD_MS) { rule.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().isEmpty() }
        assertTrue("the page view is the same one", pageView() === before)
        rule.waitUntil(LOAD_MS) { before.height == height }
    }

    @Test
    fun choosing_a_theme_applies_at_once_and_is_saved() {
        val pick = { from: Int, to: Int ->
            rule.onNodeWithText(app.getString(from)).performClick()
            rule.onNodeWithText(app.getString(to)).performClick()
            rule.waitForIdle()
        }
        rule.onNodeWithContentDescription(app.getString(R.string.menu)).performClick()
        rule.onNodeWithText(app.getString(R.string.settings)).performScrollTo().performClick()
        pick(R.string.theme_system, R.string.theme_dark)
        assertEquals(ThemeKind.DARK, checkNotNull(browser.core).theme())
        assertFalse("light icons on dark", darkClock())
        pick(R.string.theme_dark, R.string.theme_light)
        assertTrue("dark icons on light", darkClock())
        pick(R.string.theme_light, R.string.theme_system)
        assertEquals(ThemeKind.SYSTEM, browser.theme)
    }

    @Test
    fun regression_private_tabs_have_a_readable_clock_in_the_light_theme() {
        onMain {
            browser.chooseTheme(ThemeKind.LIGHT)
            browser.dispatch(BrowserCommand.OpenTab(null, true))
        }
        try {
            rule.waitUntil(LOAD_MS) { !darkClock() }
        } finally {
            onMain { browser.chooseTheme(ThemeKind.SYSTEM) }
        }
    }

    @Test
    fun regression_looking_at_normal_tabs_never_unprotects_a_private_page() {
        onMain { browser.dispatch(BrowserCommand.OpenTab(null, true)) }
        rule.waitUntil(LOAD_MS) { screenIsHidden() }
        val count = app.resources.getQuantityString(R.plurals.tabs_open, 1, 1)
        rule.onNodeWithContentDescription(count).performClick()
        rule.onNodeWithText(app.getString(R.string.tabs)).performClick()
        rule.waitUntil(LOAD_MS) { !screenIsHidden() }
        onMain { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitUntil(LOAD_MS) { screenIsHidden() }
        rule.onNodeWithText(app.getString(R.string.private_label)).assertIsDisplayed()
    }

    @Test
    fun pulling_a_page_down_reloads_it() {
        open(private = false, path = "/long")
        waitForTab { it.title == "long" && !it.loading }
        assertEquals(1, loads("/long"))
        drag(from = 0.2f, to = 0.25f)
        Thread.sleep(QUIET_PULL_MS)
        assertEquals("a short pull does nothing", 1, loads("/long"))
        drag(from = 0.2f, to = 0.8f)
        rule.waitUntil(LOAD_MS) { loads("/long") == 2 }
        waitForTab { it.title == "long" && !it.loading }
        // Down the page, the same movement scrolls back up.
        drag(from = 0.8f, to = 0.2f)
        waitForTab { it.title == "scrolled" }
        drag(from = 0.3f, to = 0.6f)
        Thread.sleep(QUIET_PULL_MS)
        assertEquals("scrolling up does not reload", 2, loads("/long"))
    }

    @Test
    fun a_page_that_uses_the_pull_itself_is_not_reloaded() {
        open(private = false, path = "/no-pull")
        waitForTab { it.title == "no-pull" && !it.loading }
        drag(from = 0.2f, to = 0.8f)
        waitForTab { it.title == "moved" }
        Thread.sleep(QUIET_PULL_MS)
        assertEquals(1, loads("/no-pull"))
    }

    private fun loads(path: String) = site.requested.count { it == path }

    /** One finger up or down the middle of the screen, in parts of its height. */
    private fun drag(from: Float, to: Float) {
        Thread.sleep(PAINT_MS)
        val view = rule.activity.window.decorView
        val start = SystemClock.uptimeMillis()
        val send = { action: Int, part: Float ->
            val event = MotionEvent.obtain(
                start, SystemClock.uptimeMillis(), action, view.width / 2f, view.height * part, 0,
            )
            event.source = InputDevice.SOURCE_TOUCHSCREEN
            instrumentation.sendPointerSync(event)
            event.recycle()
        }
        send(MotionEvent.ACTION_DOWN, from)
        for (i in 1..DRAG_STEPS) {
            Thread.sleep(16)
            send(MotionEvent.ACTION_MOVE, from + (to - from) * i / DRAG_STEPS)
        }
        send(MotionEvent.ACTION_UP, to)
    }

    private fun darkClock(): Boolean {
        var dark = false
        onMain {
            val window = rule.activity.window
            dark = WindowCompat.getInsetsController(window, window.decorView)
                .isAppearanceLightStatusBars
        }
        return dark
    }

    private fun openInNewTab(url: String?, private: Boolean = false) =
        onMain { browser.dispatch(BrowserCommand.OpenTab(url, private)) }

    private fun waitForText(text: String) = rule.waitUntil(LOAD_MS) {
        val node = rule.onNode(hasSetTextAction()).fetchSemanticsNode()
        node.config.getOrNull(SemanticsProperties.EditableText)?.text == text
    }

    private fun pageView(): View? {
        fun find(view: View): View? = when (view) {
            is GeckoView -> view
            is ViewGroup -> (0 until view.childCount).firstNotNullOfOrNull { find(view.getChildAt(it)) }
            else -> null
        }
        var found: View? = null
        onMain { found = find(rule.activity.window.decorView) }
        return found
    }

    @Test
    fun regression_a_page_cannot_show_another_address_while_a_load_hangs() {
        // Both ways out of a page: plain HTTP to another host goes through
        // the core, another port of an allowed host straight to the engine.
        for (host in listOf("127.0.0.3", "127.0.0.2")) {
            ServerSocket(0, 5, InetAddress.getByName(host)).use { silent ->
                silent.soTimeout = LOAD_MS.toInt()
                val target = "$host:${silent.localPort}"
                open(private = false, path = "/leave?$target")
                silent.accept().use { // the load hangs from here on
                    rule.waitForIdle()
                    val tab = waitForTab { it.loading }
                    val shown = tab.url.orEmpty()
                    assertTrue("shows $shown", shown.startsWith(site.address))
                    val page = onMainGet { browser.engine.pageUrl(tab.id) }
                    assertTrue("asks as $page", page.orEmpty().startsWith(site.address))
                }
            }
            onMain { browser.dispatch(BrowserCommand.Burn) }
            site.requested.clear()
        }
    }

    @Test
    fun regression_staying_on_a_page_brings_its_address_back() {
        ServerSocket(0, 5, InetAddress.getByName("127.0.0.3")).use { silent ->
            open(private = false, path = "/stay")
            waitForTab { it.title == "stay" && !it.loading }
            // Gecko lets a page ask only after a real touch.
            val tab = waitForTab { touchPage(); it.title == "touched" }
            val target = "https://127.0.0.3:${silent.localPort}/"
            onMain { browser.dispatch(BrowserCommand.Navigate(tab.id, target)) }
            rule.waitUntil(LOAD_MS) { clickInDialog(app.getString(R.string.leave_no)) }
            val stayed = waitForTab { !it.loading }
            assertTrue("shows ${stayed.url}", stayed.url.orEmpty().startsWith(site.address))
            assertEquals(null, stayed.loadError)
        }
    }

    private fun touchPage() {
        val view = rule.activity.window.decorView
        instrumentation.uiAutomation.executeShellCommand(
            "input tap ${view.width / 2} ${view.height / 2}"
        ).close()
        Thread.sleep(500)
    }

    /** Dialogs of pages are Android's own, outside Compose. */
    private fun clickInDialog(text: String): Boolean {
        val root = instrumentation.uiAutomation.rootInActiveWindow ?: return false
        val button = root.findAccessibilityNodeInfosByText(text)
            .firstOrNull { it.isClickable } ?: return false
        return button.performAction(
            android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK
        )
    }

    @Test
    fun regression_a_private_tab_asks_before_another_app_opens() {
        onMain { browser.dispatch(BrowserCommand.OpenTab(null, true)) }
        val tab = checkNotNull(browser.snapshot.active)
        onMain { browser.onExternalLink(tab, "tel:123") }
        rule.onNodeWithText(app.getString(R.string.other_app_title)).assertIsDisplayed()
        rule.onNodeWithText(app.getString(R.string.cancel)).performClick()
        rule.onNodeWithText(app.getString(R.string.other_app_title)).assertDoesNotExist()
    }

    @Test
    fun regression_the_keyboard_must_not_learn_addresses() {
        rule.onNodeWithText(app.getString(R.string.address_hint)).performClick()
        rule.onNode(hasSetTextAction()).performClick()
        val flag = android.view.inputmethod.EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
        rule.waitUntil(LOAD_MS) { imeOptions().any { it and flag != 0 } }
    }

    @Test
    fun regression_the_keyboard_opens_for_a_page_after_another_screen() {
        open(private = false, path = "/field")
        waitForTab { it.title == "field" && !it.loading }
        tapPage()
        rule.waitUntil("keyboard on a fresh page", LOAD_MS) { keyboardIsOpen() }

        // Any screen over the page; the address bar is the most common one.
        rule.onNodeWithText(site.address.removePrefix("http://")).performClick()
        rule.onNode(hasSetTextAction()).assertIsDisplayed()
        onMain { rule.activity.onBackPressedDispatcher.onBackPressed() }
        // The screen only fades out while the test waits for it, and until
        // then it would take the tap.
        rule.waitUntil(LOAD_MS) { rule.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().isEmpty() }
        rule.waitUntil("keyboard closed again", LOAD_MS) { !keyboardIsOpen() }
        rule.waitForIdle()

        tapPage()
        rule.waitUntil("focus after the address bar", LOAD_MS) {
            onMainGet { rule.activity.currentFocus } === pageView()
        }
        rule.waitUntil("keyboard after the address bar", LOAD_MS) { keyboardIsOpen() }
    }

    private fun keyboardIsOpen() = onMainGet {
        ViewCompat.getRootWindowInsets(rule.activity.window.decorView)
            ?.isVisible(WindowInsetsCompat.Type.ime()) == true
    }

    /** What the keyboard was told about the fields it served. */
    private fun imeOptions(): List<Int> {
        val out = instrumentation.uiAutomation.executeShellCommand("dumpsys input_method")
        val dump = android.os.ParcelFileDescriptor.AutoCloseInputStream(out)
            .bufferedReader().use { it.readText() }
        return Regex("imeOptions=0x([0-9a-f]+)").findAll(dump)
            .map { it.groupValues[1].toLong(16).toInt() }.toList()
    }

    private fun screenIsHidden(): Boolean {
        val flag = android.view.WindowManager.LayoutParams.FLAG_SECURE
        return rule.activity.window.attributes.flags and flag != 0
    }

    /** Open the site: refused without HTTPS first, then allowed by a tap. */
    private fun open(private: Boolean, path: String = "/") {
        onMain { browser.dispatch(BrowserCommand.OpenTab(site.address + path, private)) }
        waitForTab { it.loadError == LoadErrorKind.HTTPS_UNAVAILABLE }
        assertTrue("nothing goes over plain HTTP before the tap", site.requested.isEmpty())
        rule.onNodeWithText(app.getString(R.string.action_http)).performClick()
    }

    /**
     * A real touch: pages may open a tab only then. The title and the end of
     * the load can come before the page is on screen, and an early tap is lost.
     */
    private fun tapPage() {
        Thread.sleep(PAINT_MS)
        val view = rule.activity.window.decorView
        val x = view.width / 2f
        val y = view.height / 2f
        val start = SystemClock.uptimeMillis()
        for (action in listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP)) {
            val event = MotionEvent.obtain(start, SystemClock.uptimeMillis(), action, x, y, 0)
            instrumentation.sendPointerSync(event)
            event.recycle()
        }
    }

    private fun waitForTab(done: (TabInfo) -> Boolean): TabInfo {
        val tab = { browser.snapshot.tabs.firstOrNull { it.id == browser.snapshot.active } }
        try {
            rule.waitUntil(LOAD_MS) { tab()?.let(done) == true }
        } catch (e: androidx.compose.ui.test.ComposeTimeoutException) {
            val t = tab()
            throw AssertionError(
                "tab: url=${t?.url} title=${t?.title} error=${t?.loadError} loading=${t?.loading} " +
                    "blocked=${t?.blockedCount} shieldsFailed=${browser.shieldsFailed} " +
                    "requested=${site.requested}", e,
            )
        }
        return checkNotNull(tab())
    }

    private fun history(): List<String> = runBlocking {
        browser.withData { data -> data.history(100u, 0u).map { it.url } }.orEmpty()
    }

    private fun onMain(block: () -> Unit) = instrumentation.runOnMainSync(block)

    private fun <T> onMainGet(block: () -> T): T {
        var result: T? = null
        onMain { result = block() }
        @Suppress("UNCHECKED_CAST")
        return result as T
    }

    private companion object {
        const val START_MS = 60_000L
        const val LOAD_MS = 60_000L
        const val PAINT_MS = 1_000L
        const val DRAG_STEPS = 30

        /** Time for a wrong reload to happen. */
        const val QUIET_PULL_MS = 2_000L

        /** Longer than the app waits for the extension. */
        const val QUIET_MS = 17_000L
        /** Leaves for the address in its query once it is on screen. */
        val LEAVE = """
            <!doctype html><meta charset="utf-8"><title>leave</title><p>Hello</p>
            <script>
              addEventListener("load", () => setTimeout(() => {
                location.href = "http://" + location.search.slice(1) + "/";
              }, 500));
            </script>
        """.trimIndent()
        val LONG = """
            <!doctype html><meta charset="utf-8"><title>long</title>
            <meta name="viewport" content="width=device-width">
            <body style="height: 1000vh"><p>Hello</p>
            <script>
              addEventListener("scroll", () => { if (scrollY > 0) document.title = "scrolled"; });
            </script>
        """.trimIndent()
        /** A map or a game: it handles the finger itself. */
        val NO_PULL = """
            <!doctype html><meta charset="utf-8"><title>no-pull</title>
            <body style="height: 100vh"><p>Hello</p>
            <script>
              addEventListener("touchstart", (e) => e.preventDefault(), { passive: false });
              addEventListener("touchmove", () => { document.title = "moved"; });
            </script>
        """.trimIndent()
        /** A text field wherever it is tapped. */
        val FIELD = """
            <!doctype html><meta charset="utf-8"><title>field</title>
            <meta name="viewport" content="width=device-width">
            <style>body { margin: 0 } textarea { width: 100%; height: 100vh }</style>
            <textarea aria-label="Text"></textarea>
        """.trimIndent()
        /** Asks before the user leaves. */
        val STAY = """
            <!doctype html><meta charset="utf-8"><title>stay</title>
            <body style="height: 100vh"><p>Hello</p>
            <script>
              addEventListener("click", () => { document.title = "touched"; });
              addEventListener("beforeunload", (e) => e.preventDefault());
            </script>
        """.trimIndent()
        val PAGE = """
            <!doctype html><meta charset="utf-8"><title>loading</title>
            <script src="/good.js"></script><script src="/ad-scroll.js"></script>
            <style>html, body { height: 100% }</style>
            <body onclick="window.open('/ad_pop.php?z=1')">
            <p>Hello</p>
            <!-- The page insists on showing its ad. -->
            <div class="ad_banner" id="box" style="display: block !important">ad</div>
            <script>
              let tries = 0;
              const check = () => {
                const shown = getComputedStyle(document.getElementById("box")).display;
                if (shown !== "none" && tries++ < 100) return setTimeout(check, 100);
                document.title = ["done", shown, !!window.good, !!window.ad].join(" ");
              };
              addEventListener("load", check);
            </script>
        """.trimIndent()
        /** Nobody answers there. Not a port that Gecko itself refuses. */
        const val OTHER_SITE = "http://127.0.0.4:4999"
        /** The ad's picture does not load; its close button is in its link. */
        val AD_WINDOW = """
            <!doctype html><meta charset="utf-8"><title>window</title>
            <p>Hello</p>
            <div id="ad" style="position: fixed; inset: 0; z-index: 9999">
              <a href="$OTHER_SITE/"><img src="$OTHER_SITE/ad.png"><b class="close">x</b></a>
            </div>
            <script>
              setInterval(() => {
                document.title = "window " + getComputedStyle(document.getElementById("ad")).display;
              }, 200);
            </script>
        """.trimIndent()
        val HIJACK = """
            <!doctype html><meta charset="utf-8"><title>/hijack</title>
            <style>html, body { height: 100% }</style>
            <body onclick="window.open('$OTHER_SITE/')">
        """.trimIndent()
        /** Any place that is tapped is on a close button. */
        fun close(then: String) = """
            <!doctype html><meta charset="utf-8">
            <meta name="viewport" content="width=device-width">
            <style>
              body { margin: 0; display: flex; flex-wrap: wrap }
              i { width: 60px; height: 60px }
            </style>
            <script>
              document.title = location.pathname;
              for (let n = 0; n < 200; n++) document.write('<i class="close-btn">x</i>');
              addEventListener("click", () => { $then; });
            </script>
        """.trimIndent()
        val AWAY = """
            <!doctype html><meta charset="utf-8"><title>away</title>
            <a href="$OTHER_SITE/" target="_blank" style="display: block; height: 2000px">Away</a>
        """.trimIndent()
        val LINKS = """
            <!doctype html><meta charset="utf-8"><title>links</title>
            <style>html, body { height: 100% }</style>
            <body onclick="document.title = 'tapped'; window.open('/story')">
        """.trimIndent()
    }
}
