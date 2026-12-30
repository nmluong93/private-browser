package app.privatebrowser

import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import app.privatebrowser.adapters.AndroidPlatform
import app.privatebrowser.adapters.GeckoEngine
import app.privatebrowser.adapters.KeystoreSecureStore
import app.privatebrowser.adapters.ShieldsExtension
import app.privatebrowser.adapters.TabDelegates
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.pb_ffi.AdapterException
import uniffi.pb_ffi.EnginePrivacyInfo
import uniffi.pb_ffi.FindRequestInfo
import uniffi.pb_ffi.RuleFormatKind

/** `pb_ports::conformance`, case by case, on the real Android adapters. */
@RunWith(AndroidJUnit4::class)
class PortConformanceTest {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val context = instrumentation.targetContext

    @Test
    fun secure_store() {
        val store = KeystoreSecureStore(context, "pb-conformance")
        store.delete("k")
        assertNull(store.get("k"))
        store.put("k", "one".toByteArray())
        assertArrayEquals("one".toByteArray(), store.get("k"))
        store.put("k", "two".toByteArray())
        assertArrayEquals("two".toByteArray(), store.get("k"))
        // Values survive a restart: another instance reads the same store.
        assertArrayEquals(
            "two".toByteArray(), KeystoreSecureStore(context, "pb-conformance").get("k"),
        )
        store.delete("k")
        assertNull(store.get("k"))
        store.delete("k")
    }

    @Test
    fun platform() {
        val platform = AndroidPlatform(context)
        val draws = List(64) { platform.randomBytes(24u).toList() }
        assertEquals(64, draws.toSet().size)
        assertEquals(13, platform.randomBytes(13u).size)
        assertFalse(draws.first().all { it == 0.toByte() })
        val first = platform.nowUnixMs()
        assertTrue(platform.nowUnixMs() >= first)
        assertTrue(platform.dataDir().startsWith(context.dataDir.path))
    }

    @Test
    fun shields_target() {
        val target = ShieldsExtension()
        assertEquals(listOf(RuleFormatKind.PER_REQUEST_MATCHER), target.acceptedFormats())
        target.apply(RuleFormatKind.PER_REQUEST_MATCHER, ByteArray(0))
        assertThrows(AdapterException.Unsupported::class.java) {
            target.apply(RuleFormatKind.WEB_KIT_CONTENT_RULES, ByteArray(0))
        }
    }

    @Test
    fun engine() {
        val browser = (context.applicationContext as PrivateBrowserApp).browser
        rule.waitUntil(60_000) { browser.core != null }
        instrumentation.runOnMainSync { checkEngine(browser) }
    }

    private fun checkEngine(browser: Browser) {
        val page = PageUi()
        val engine = GeckoEngine(
            browser.runtime,
            TabDelegates(ShieldsExtension(), page, page.prompts) {
                TabPermissions(it, browser, page)
            },
        )
        engine.releaseLoads()
        assertEquals(engine.capabilities(), engine.capabilities())

        engine.openTab(1u, false)
        engine.openTab(1u, false)
        engine.loadUrl(1u, "about:blank")
        engine.closeTab(1u)
        for (call in listOf<() -> Unit>(
            { engine.closeTab(1u) },
            { engine.loadUrl(1u, "about:blank") },
            { engine.goBack(1u) },
            { engine.goForward(1u) },
            { engine.reload(1u) },
            { engine.stop(1u) },
            { engine.find(1u, FindRequestInfo.Next) },
            { engine.setZoom(1u, 125u) },
            { engine.setMuted(1u, true) },
            { engine.setDesktopMode(1u, true) },
        )) {
            assertThrows(AdapterException.UnknownTab::class.java) { call() }
        }

        engine.openTab(3u, false)
        engine.goBack(3u)
        engine.goForward(3u)
        engine.stop(3u)
        engine.find(3u, FindRequestInfo.Next)
        engine.find(3u, FindRequestInfo.Previous)
        engine.find(3u, FindRequestInfo.Stop)
        engine.reload(3u)
        engine.find(3u, FindRequestInfo.Start("example"))
        engine.find(3u, FindRequestInfo.Next)
        engine.find(3u, FindRequestInfo.Stop)
        assertThrows(AdapterException.Unsupported::class.java) { engine.setZoom(3u, 125u) }
        engine.setDesktopMode(3u, true)
        engine.setDesktopMode(3u, false)
        engine.setMuted(3u, true)
        engine.setMuted(3u, false)
        engine.closeTab(3u)

        engine.applyPrivacy(EnginePrivacyInfo(true, true, true))
        engine.clearWebsiteData()
        engine.clearSiteData("example.org")
        engine.openTab(2u, true)
        engine.closeTab(2u)
    }
}
