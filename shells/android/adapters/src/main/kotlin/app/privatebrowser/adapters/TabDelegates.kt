package app.privatebrowser.adapters

import org.mozilla.geckoview.AllowOrDeny
import org.mozilla.geckoview.GeckoResult
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.MediaSession
import org.mozilla.geckoview.WebRequestError
import org.mozilla.geckoview.WebResponse
import uniffi.pb_ffi.EngineEventInfo
import uniffi.pb_ffi.LoadErrorKind

/** What a page asks of the app's window. */
interface PageHost {
    fun onFullScreen(tab: ULong, fullScreen: Boolean)

    fun onLinkLongPress(tab: ULong, url: String)

    fun onDownload(tab: ULong, response: WebResponse)
}

/**
 * Turns GeckoView's callbacks for one tab into engine events. [prompts] and
 * [permissions] show dialogs; both know which tab asks.
 */
class TabDelegates(
    private val shields: ShieldsExtension,
    private val host: PageHost,
    private val prompts: GeckoSession.PromptDelegate,
    private val permissions: (ULong) -> GeckoSession.PermissionDelegate,
) {
    internal fun attach(tab: GeckoTab, engine: GeckoEngine) {
        val session = tab.session
        session.navigationDelegate = Navigation(tab, engine)
        session.progressDelegate = Progress(tab, engine)
        session.contentDelegate = Content(tab, engine)
        session.historyDelegate = History(tab)
        session.mediaSessionDelegate = Media(tab, engine)
        session.promptDelegate = prompts
        session.permissionDelegate = permissions(tab.id)
        shields.attach(tab)
    }

    internal fun pageWaits() = shields.pageWaits()

    internal fun detach(tab: GeckoTab) {
        shields.detach(tab)
        with(tab.session) {
            navigationDelegate = null
            progressDelegate = null
            contentDelegate = null
            historyDelegate = null
            mediaSessionDelegate = null
            promptDelegate = null
            permissionDelegate = null
        }
    }

    private inner class Navigation(val tab: GeckoTab, val engine: GeckoEngine) :
        GeckoSession.NavigationDelegate {
        override fun onLoadRequest(
            session: GeckoSession,
            request: GeckoSession.NavigationDelegate.LoadRequest,
        ): GeckoResult<AllowOrDeny>? {
            if (request.target == GeckoSession.NavigationDelegate.TARGET_WINDOW_NEW) {
                return GeckoResult.allow() // decided in onNewSession
            }
            if (!request.hasUserGesture || request.isRedirect || request.uri == tab.requestedUrl) {
                return decide(session, request)
            }
            val result = GeckoResult<AllowOrDeny>()
            shields.afterTap(tab) {
                val open = engine.tabs().any { it === tab }
                result.completeFrom(if (open) decide(session, request) else GeckoResult.deny())
            }
            return result
        }

        private fun decide(
            session: GeckoSession,
            request: GeckoSession.NavigationDelegate.LoadRequest,
        ): GeckoResult<AllowOrDeny> {
            if (
                !tab.movingInHistory && request.uri != tab.requestedUrl &&
                shields.refusesLeaving(tab, request.uri, request.isRedirect)
            ) {
                if (request.isRedirect) tab.deadEnd = tab.detour
                engine.events?.onPopupBlocked(tab.id, request.uri, tab.private)
                return GeckoResult.deny()
            }
            if (!request.isRedirect) {
                tab.detour = request.uri
                tab.deadEnd = null
            }
            when (engine.sort(tab, request)) {
                MainLoad.PROCEED -> {
                    // Asked for every page: typed, tapped or redirected to.
                    if (engine.refuses(tab, request.uri)) {
                        fail(request.uri, LoadErrorKind.DANGEROUS_SITE)
                        // Else Gecko shows the answer that redirected as a
                        // page, in place of the one to go back to.
                        if (request.isRedirect) session.stop()
                        return GeckoResult.deny()
                    }
                    // The page's own idea: the tab must not show the new
                    // address over the old page.
                    if (startedByPage(request.uri, tab.requestedUrl, request.isRedirect)) {
                        // It still runs behind a warning, and this ends that.
                        engine.leaveWarning(tab)
                        engine.report(EngineEventInfo.LoadingUrl(tab.id, request.uri))
                    }
                    return GeckoResult.allow()
                }
                MainLoad.ASK_CORE -> engine.events?.onNavigateRequested(tab.id, request.uri)
                MainLoad.HTTPS_UNAVAILABLE -> {
                    // Under its HTTPS address, as when the core upgrades a
                    // page itself: "open without security" starts from it.
                    val secure = "https:" + request.uri.substringAfter(':')
                    fail(secure, LoadErrorKind.HTTPS_UNAVAILABLE)
                }
                MainLoad.EXTERNAL_APP -> engine.events?.onExternalLink(tab.id, request.uri)
                MainLoad.REFUSE -> Unit
            }
            return GeckoResult.deny()
        }

        // A dangerous page inside another one stays empty.
        override fun onSubframeLoadRequest(
            session: GeckoSession,
            request: GeckoSession.NavigationDelegate.LoadRequest,
        ): GeckoResult<AllowOrDeny>? =
            if (engine.refuses(tab, request.uri)) {
                shields.frameRefused(tab)
                GeckoResult.deny()
            } else {
                GeckoResult.allow()
            }

        // The core numbers tabs, so the new page opens as a tab of its own,
        // without a link back to the page that opened it.
        override fun onNewSession(session: GeckoSession, uri: String): GeckoResult<GeckoSession>? {
            if (uri.startsWith("https://") || uri.startsWith("http://")) {
                shields.afterTap(tab) {
                    shields.checkPopup(tab, uri) { blocked ->
                        if (blocked) engine.events?.onPopupBlocked(tab.id, uri, tab.private)
                        else engine.events?.onNewTabRequested(uri, tab.private)
                    }
                }
            }
            return null
        }

        override fun onLocationChange(
            session: GeckoSession,
            url: String?,
            perms: MutableList<GeckoSession.PermissionDelegate.ContentPermission>,
            hasUserGesture: Boolean,
        ) {
            if (url != null && url == tab.deadEnd) {
                // Not a page the user asked for: return to the one before.
                tab.deadEnd = null
                session.goBack()
                return
            }
            tab.pageUrl = url
            // A step within the page starts no load.
            if (url == tab.requestedUrl) tab.awaitingStart = false
            if (url == null || url == "about:blank" || tab.failed) return
            tab.url = url
            engine.report(EngineEventInfo.UrlChanged(tab.id, url))
        }

        override fun onCanGoBack(session: GeckoSession, canGoBack: Boolean) {
            tab.canGoBack = canGoBack
            reportHistory()
        }

        override fun onCanGoForward(session: GeckoSession, canGoForward: Boolean) {
            tab.canGoForward = canGoForward
            reportHistory()
        }

        override fun onLoadError(
            session: GeckoSession,
            uri: String?,
            error: WebRequestError,
        ): GeckoResult<String>? {
            if (!tab.failed) fail(uri, loadErrorKind(error.code, error.category))
            return null // the app draws the error page itself
        }

        /** The error page stands under [url], the address that failed. */
        private fun fail(url: String?, kind: LoadErrorKind) {
            tab.failed = true
            tab.refused = kind == LoadErrorKind.DANGEROUS_SITE
            tab.awaitingStart = false
            if (url != null) {
                tab.url = url
                engine.report(EngineEventInfo.LoadingUrl(tab.id, url))
            }
            engine.report(EngineEventInfo.LoadFailed(tab.id, kind))
        }

        private fun reportHistory() = engine.report(
            EngineEventInfo.HistoryChanged(tab.id, tab.canGoBack, tab.canGoForward)
        )
    }

    private class History(val tab: GeckoTab) : GeckoSession.HistoryDelegate {
        override fun onHistoryStateChange(
            session: GeckoSession,
            historyList: GeckoSession.HistoryDelegate.HistoryList,
        ) {
            tab.visited = historyList.takeLast(MAX_VISITED).mapTo(HashSet()) { it.uri }
        }
    }

    private class Progress(val tab: GeckoTab, val engine: GeckoEngine) :
        GeckoSession.ProgressDelegate {
        override fun onPageStart(session: GeckoSession, url: String) {
            tab.loading = url != "about:blank"
            if (!tab.loading) return
            tab.awaitingStart = false
            tab.failed = false
            tab.refused = false
            tab.mustLoad = false
            tab.searching = false
            engine.report(EngineEventInfo.LoadStarted(tab.id))
        }

        override fun onProgressChange(session: GeckoSession, progress: Int) {
            if (tab.failed || !tab.loading) return
            engine.report(
                EngineEventInfo.Progress(tab.id, progress.coerceIn(0, 100).toUByte())
            )
        }

        override fun onPageStop(session: GeckoSession, success: Boolean) {
            // The end of the blank page would tell the core that the address
            // it just upgraded to HTTPS had loaded.
            if (!tab.loading) return
            tab.loading = false
            // The old page's load made way for the one the core asked for.
            if (tab.awaitingStart) return
            tab.movingInHistory = false
            if (!tab.failed) engine.report(EngineEventInfo.LoadFinished(tab.id))
        }
    }

    private inner class Content(val tab: GeckoTab, val engine: GeckoEngine) :
        GeckoSession.ContentDelegate {
        override fun onTitleChange(session: GeckoSession, title: String?) {
            if (title.isNullOrEmpty() || tab.failed) return
            engine.report(EngineEventInfo.TitleChanged(tab.id, title))
        }

        override fun onFullScreen(session: GeckoSession, fullScreen: Boolean) =
            host.onFullScreen(tab.id, fullScreen)

        override fun onContextMenu(
            session: GeckoSession,
            screenX: Int,
            screenY: Int,
            element: GeckoSession.ContentDelegate.ContextElement,
        ) {
            element.linkUri?.let { host.onLinkLongPress(tab.id, it) }
        }

        override fun onExternalResponse(session: GeckoSession, response: WebResponse) =
            host.onDownload(tab.id, response)

        override fun onCrash(session: GeckoSession) = died()

        override fun onKill(session: GeckoSession) = died()

        private fun died() {
            tab.failed = true
            tab.refused = false
            tab.awaitingStart = false
            engine.revive(tab)
            // What a retry loads.
            tab.url?.let { engine.report(EngineEventInfo.LoadingUrl(tab.id, it)) }
            engine.report(EngineEventInfo.LoadFailed(tab.id, LoadErrorKind.OTHER))
        }
    }

    private class Media(val tab: GeckoTab, val engine: GeckoEngine) : MediaSession.Delegate {
        override fun onActivated(session: GeckoSession, mediaSession: MediaSession) {
            tab.media = mediaSession
            if (tab.muted) mediaSession.muteAudio(true)
        }

        override fun onDeactivated(session: GeckoSession, mediaSession: MediaSession) {
            tab.media = null
            playing(false)
        }

        override fun onPlay(session: GeckoSession, mediaSession: MediaSession) = playing(true)

        override fun onPause(session: GeckoSession, mediaSession: MediaSession) = playing(false)

        override fun onStop(session: GeckoSession, mediaSession: MediaSession) = playing(false)

        private fun playing(now: Boolean) =
            engine.report(EngineEventInfo.AudioChanged(tab.id, now))
    }

    private companion object {
        /** Gecko itself keeps 50 pages per tab. */
        const val MAX_VISITED = 50
    }
}
