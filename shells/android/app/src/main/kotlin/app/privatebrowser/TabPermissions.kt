package app.privatebrowser

import android.Manifest
import android.os.Handler
import android.os.Looper
import org.mozilla.geckoview.GeckoResult
import org.mozilla.geckoview.GeckoRuntime
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.GeckoSession.PermissionDelegate
import org.mozilla.geckoview.GeckoSession.PermissionDelegate.ContentPermission
import org.mozilla.geckoview.GeckoSession.PermissionDelegate.MediaSource
import uniffi.pb_ffi.BrowserException
import uniffi.pb_ffi.PermissionAnswerKind
import uniffi.pb_ffi.PermissionKind
import uniffi.pb_ffi.PermissionPromptInfo

/**
 * What the pages of one tab may use. The core decides whether to allow,
 * refuse or ask (ADR 0015); anything it does not know is refused.
 */
class TabPermissions(
    private val tab: ULong,
    private val browser: Browser,
    private val page: PageUi,
) : PermissionDelegate {
    override fun onContentPermissionRequest(
        session: GeckoSession,
        perm: ContentPermission,
    ): GeckoResult<Int> {
        if (perm.permission == PermissionDelegate.PERMISSION_AUTOPLAY_INAUDIBLE) {
            return GeckoResult.fromValue(ContentPermission.VALUE_ALLOW)
        }
        if (perm.permission != PermissionDelegate.PERMISSION_GEOLOCATION) {
            return GeckoResult.fromValue(ContentPermission.VALUE_DENY)
        }
        val result = GeckoResult<Int>()
        ask(PermissionKind.LOCATION) { granted ->
            result.complete(
                if (granted) ContentPermission.VALUE_ALLOW else ContentPermission.VALUE_DENY
            )
            forgetSoon()
        }
        return result
    }

    override fun onMediaPermissionRequest(
        session: GeckoSession,
        uri: String,
        video: Array<out MediaSource>?,
        audio: Array<out MediaSource>?,
        callback: PermissionDelegate.MediaCallback,
    ) {
        val camera = video?.firstOrNull { it.source == MediaSource.SOURCE_CAMERA }
        val microphone = audio?.firstOrNull { it.source == MediaSource.SOURCE_MICROPHONE }
        // Screen capture and anything newer is refused.
        if (camera == null && microphone == null) return callback.reject()
        val needed = listOfNotNull(
            camera?.let { PermissionKind.CAMERA },
            microphone?.let { PermissionKind.MICROPHONE },
        )
        askAll(needed) { granted ->
            if (granted) callback.grant(camera, microphone) else callback.reject()
        }
    }

    /** Android's own permission, asked only once a site needs it. */
    override fun onAndroidPermissionsRequest(
        session: GeckoSession,
        permissions: Array<out String>?,
        callback: PermissionDelegate.Callback,
    ) {
        val wanted = permissions.orEmpty().filter { it in KNOWN }.toTypedArray()
        if (wanted.isEmpty() || wanted.size != permissions?.size) return callback.reject()
        page.askSystem(wanted) { granted ->
            if (granted) callback.grant() else callback.reject()
            forgetSoon()
        }
    }

    // Gecko stores each answer for good, right after it gets it.
    private fun forgetSoon() {
        Handler(Looper.getMainLooper())
            .postDelayed({ forgetEnginePermissions(browser.runtime) }, FORGET_MS)
    }

    private fun askAll(kinds: List<PermissionKind>, done: (Boolean) -> Unit) {
        val first = kinds.firstOrNull() ?: return done(true)
        ask(first) { granted ->
            if (granted) askAll(kinds.drop(1), done) else done(false)
        }
    }

    private fun ask(kind: PermissionKind, done: (Boolean) -> Unit) {
        val core = browser.core ?: return done(false)
        // The page on screen asks, also for a frame inside it. Not the tab's
        // address: that may already be the next page's.
        val url = browser.engine.pageUrl(tab) ?: return done(false)
        val prompt = try {
            core.permissionPrompt(tab, kind, url)
        } catch (_: BrowserException) {
            return done(false)
        }
        when (prompt) {
            PermissionPromptInfo.Allow -> done(true)
            PermissionPromptInfo.Block -> done(false)
            is PermissionPromptInfo.Ask -> {
                if (browser.snapshot.active != tab) return done(false)
                page.cancelAsk()
                page.ask = Ask.Permission(prompt.site, kind) { answer ->
                    // The page may have changed while the question was open.
                    val now = browser.engine.pageUrl(tab).orEmpty()
                    val granted = runCatching {
                        core.answerPermission(tab, kind, now, prompt.site, answer)
                    }.getOrDefault(false)
                    if (answer == PermissionAnswerKind.ALLOW_ALWAYS ||
                        answer == PermissionAnswerKind.NEVER
                    ) {
                        browser.saveSettings()
                    }
                    done(granted)
                }
            }
        }
    }

    private companion object {
        const val FORGET_MS = 1_000L
        val KNOWN = setOf(
            Manifest.permission.CAMERA,
            Manifest.permission.RECORD_AUDIO,
            Manifest.permission.ACCESS_FINE_LOCATION,
            Manifest.permission.ACCESS_COARSE_LOCATION,
        )
    }
}

/**
 * Drop the answers Gecko stored: the core alone remembers them, so "allow
 * this time" stays one time and a withdrawn permission is really gone.
 */
internal fun forgetEnginePermissions(runtime: GeckoRuntime) {
    val storage = runtime.storageController
    storage.allPermissions.accept { stored ->
        stored.orEmpty()
            .filter { it.permission == PermissionDelegate.PERMISSION_GEOLOCATION }
            .forEach { storage.setPermission(it, ContentPermission.VALUE_PROMPT) }
    }
}
