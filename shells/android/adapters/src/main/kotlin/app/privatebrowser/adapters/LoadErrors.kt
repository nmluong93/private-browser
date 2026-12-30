package app.privatebrowser.adapters

import org.mozilla.geckoview.WebRequestError
import uniffi.pb_ffi.LoadErrorKind

/** The core's code for a Gecko load error. The message is never passed on. */
internal fun loadErrorKind(code: Int, category: Int): LoadErrorKind =
    when {
        category == WebRequestError.ERROR_CATEGORY_SECURITY -> LoadErrorKind.INSECURE_CONNECTION
        code == WebRequestError.ERROR_OFFLINE -> LoadErrorKind.OFFLINE
        code == WebRequestError.ERROR_UNKNOWN_HOST -> LoadErrorKind.HOST_NOT_FOUND
        code == WebRequestError.ERROR_NET_TIMEOUT -> LoadErrorKind.TIMED_OUT
        code == WebRequestError.ERROR_CONNECTION_REFUSED ||
            code == WebRequestError.ERROR_NET_RESET ||
            code == WebRequestError.ERROR_NET_INTERRUPT -> LoadErrorKind.CONNECTION_FAILED
        code == WebRequestError.ERROR_HTTPS_ONLY -> LoadErrorKind.HTTPS_UNAVAILABLE
        else -> LoadErrorKind.OTHER
    }
