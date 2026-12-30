package app.privatebrowser.adapters

import org.junit.Assert.assertEquals
import org.junit.Test
import org.mozilla.geckoview.WebRequestError
import uniffi.pb_ffi.LoadErrorKind

class LoadErrorsTest {
    @Test
    fun every_security_error_counts_as_an_unsafe_connection() {
        val category = WebRequestError.ERROR_CATEGORY_SECURITY
        for (code in listOf(WebRequestError.ERROR_SECURITY_SSL, WebRequestError.ERROR_SECURITY_BAD_CERT)) {
            assertEquals(LoadErrorKind.INSECURE_CONNECTION, loadErrorKind(code, category))
        }
    }

    @Test
    fun network_errors_map_to_their_codes_and_new_ones_to_other() {
        val net = WebRequestError.ERROR_CATEGORY_NETWORK
        assertEquals(LoadErrorKind.OFFLINE, loadErrorKind(WebRequestError.ERROR_OFFLINE, net))
        assertEquals(LoadErrorKind.TIMED_OUT, loadErrorKind(WebRequestError.ERROR_NET_TIMEOUT, net))
        assertEquals(LoadErrorKind.HOST_NOT_FOUND, loadErrorKind(WebRequestError.ERROR_UNKNOWN_HOST, net))
        assertEquals(LoadErrorKind.OTHER, loadErrorKind(-1, net))
    }
}
