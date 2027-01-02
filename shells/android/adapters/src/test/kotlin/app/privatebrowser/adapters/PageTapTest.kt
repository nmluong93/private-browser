package app.privatebrowser.adapters

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PageTapTest {
    private val tap = PageTap("https://a.example/", closes = false, at = 1_000)

    @Test
    fun a_tap_explains_what_the_page_does_only_for_a_while() {
        assertTrue(tap.mayLeave(2_000))
        assertFalse("a page may move on by itself later", tap.mayLeave(3_000))
        assertTrue("Gecko lets it open tabs for 5 seconds", tap.mayOpen(6_500))
        assertFalse(tap.mayOpen(7_000))
    }

    @Test
    fun a_tap_remembers_that_the_page_used_it() {
        assertFalse(tap.info().opened)
        tap.opened = true
        assertTrue(tap.info().opened)
        assertEquals("https://a.example/", tap.info().link)
    }
}
