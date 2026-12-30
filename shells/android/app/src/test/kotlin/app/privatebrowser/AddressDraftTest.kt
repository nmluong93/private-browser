package app.privatebrowser

import app.privatebrowser.ui.AddressDraft
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

class AddressDraftTest {
    private val typed = AddressDraft("gi").edited("git", cursorAtEnd = true)
    private val completed = typed.completed("git", "github.com/")

    @Test
    fun typing_shows_the_rest_of_a_known_host_and_enter_opens_it() {
        assertEquals("hub.com/", completed.rest)
        assertEquals("git", completed.text)
        assertEquals("github.com/", completed.enter)
    }

    @Test
    fun the_completion_stays_while_the_next_letters_fit_it() {
        assertEquals("ub.com/", completed.edited("gith", true).rest)
        assertEquals("", completed.edited("gitl", true).rest)
        assertEquals("gitl", completed.edited("gitl", true).enter)
    }

    @Test
    fun the_first_delete_refuses_the_completion_and_keeps_the_text() {
        val refused = completed.edited("gi", true)
        assertEquals("git", refused.enter)
        assertFalse(refused.completing)
        assertEquals("gi", refused.edited("gi", true).enter)
    }

    @Test
    fun deleting_or_editing_in_the_middle_never_completes() {
        assertFalse(typed.edited("gi", true).completing)
        assertFalse(typed.edited("gxit", cursorAtEnd = false).completing)
        assertFalse(typed.edited("", true).completing)
    }

    @Test
    fun typing_over_a_selected_address_completes() {
        val open = AddressDraft("https://news.example/a")
        assertEquals("ithub.com/", open.edited("g", true).completed("g", "github.com/").rest)
    }

    @Test
    fun a_late_answer_for_older_text_is_dropped() {
        assertEquals("", typed.edited("gita", true).completed("git", "github.com/").rest)
        assertEquals("", completed.edited("gi", true).completed("git", "github.com/").rest)
    }
}
