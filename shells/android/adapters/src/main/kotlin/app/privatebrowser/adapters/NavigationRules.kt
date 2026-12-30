package app.privatebrowser.adapters

import java.net.URI

/** What to do with a main-page load the engine is about to start. */
internal enum class MainLoad {
    /** Let the engine go on. */
    PROCEED,

    /** Plain HTTP from a page: cancel and let the core decide. */
    ASK_CORE,

    /** The site sent an HTTPS page to plain HTTP: report it. */
    HTTPS_UNAVAILABLE,

    /** An address for another app (phone, mail). */
    EXTERNAL_APP,

    /** Never loaded. */
    REFUSE,
}

/**
 * Sort a main-page load. [httpAllowedHost] is the host the core last loaded
 * over plain HTTP in this tab, because the user chose to (ADR 0013).
 */
internal fun sortMainLoad(
    url: String,
    fromCore: Boolean,
    redirect: Boolean,
    userGesture: Boolean,
    httpsOnly: Boolean,
    httpAllowedHost: String?,
): MainLoad {
    val scheme = url.substringBefore(':').lowercase()
    return when (scheme) {
        "https", "blob" -> MainLoad.PROCEED
        "about" -> if (url == "about:blank") MainLoad.PROCEED else MainLoad.REFUSE
        "http" ->
            when {
                fromCore || !httpsOnly -> MainLoad.PROCEED
                httpAllowedHost != null && hostOf(url) == httpAllowedHost -> MainLoad.PROCEED
                redirect -> MainLoad.HTTPS_UNAVAILABLE
                else -> MainLoad.ASK_CORE
            }
        "tel", "mailto", "sms" -> if (userGesture) MainLoad.EXTERNAL_APP else MainLoad.REFUSE
        else -> MainLoad.REFUSE
    }
}

/**
 * Whether the page on screen started this load, rather than the core, or a
 * server that redirects a load already known.
 */
internal fun startedByPage(url: String, requestedUrl: String?, redirect: Boolean): Boolean =
    !redirect && url != requestedUrl

internal fun hostOf(url: String): String? =
    runCatching { URI(url).host?.lowercase() }.getOrNull()
