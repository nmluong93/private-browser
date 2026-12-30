package app.privatebrowser.adapters

import org.junit.Assert.assertEquals
import org.junit.Test

class NavigationRulesTest {
    private fun sort(
        url: String,
        fromCore: Boolean = false,
        redirect: Boolean = false,
        gesture: Boolean = false,
        httpsOnly: Boolean = true,
        allowed: String? = null,
    ) = sortMainLoad(url, fromCore, redirect, gesture, httpsOnly, allowed)

    @Test
    fun plain_http_from_a_page_goes_through_the_core() {
        assertEquals(MainLoad.ASK_CORE, sort("http://a.example/"))
    }

    @Test
    fun a_redirect_to_plain_http_is_reported_and_never_loaded() {
        assertEquals(MainLoad.HTTPS_UNAVAILABLE, sort("http://a.example/", redirect = true))
    }

    @Test
    fun plain_http_loads_only_where_the_user_allowed_it() {
        val url = "http://a.example/b"
        assertEquals(MainLoad.PROCEED, sort(url, fromCore = true))
        assertEquals(MainLoad.PROCEED, sort(url, redirect = true, allowed = "a.example"))
        assertEquals(MainLoad.HTTPS_UNAVAILABLE, sort(url, redirect = true, allowed = "b.example"))
        assertEquals(MainLoad.PROCEED, sort(url, httpsOnly = false))
    }

    @Test
    fun other_schemes_never_load_as_pages() {
        val refused = listOf(
            "file:///etc/hosts", "javascript:alert(1)", "data:text/html,x", "about:config",
            "resource://android/assets/x", "content://x/y", "intent://x#Intent;end",
        )
        for (url in refused) assertEquals(url, MainLoad.REFUSE, sort(url, gesture = true))
    }

    @Test
    fun phone_and_mail_links_need_a_tap() {
        assertEquals(MainLoad.EXTERNAL_APP, sort("tel:123", gesture = true))
        assertEquals(MainLoad.REFUSE, sort("mailto:a@b.example"))
    }

    @Test
    fun regression_a_load_the_page_starts_is_told_apart_from_the_users() {
        val typed = "https://bank.example/"
        assertEquals(false, startedByPage(typed, typed, redirect = false))
        assertEquals(false, startedByPage("https://www.bank.example/", typed, redirect = true))
        assertEquals(true, startedByPage("https://other.example/", typed, redirect = false))
        assertEquals(true, startedByPage("https://other.example/", null, redirect = false))
    }
}
