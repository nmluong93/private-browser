package app.privatebrowser

import app.privatebrowser.ui.displayHost
import org.junit.Assert.assertEquals
import org.junit.Test

class DisplayHostTest {
    @Test
    fun regression_an_unusual_port_is_shown() {
        assertEquals("meet.example:81", displayHost("http://meet.example:81/room"))
        assertEquals("meet.example:8443", displayHost("https://www.meet.example:8443/"))
        assertEquals("meet.example:80", displayHost("https://meet.example:80/"))
    }

    @Test
    fun a_usual_port_and_www_are_left_out() {
        assertEquals("meet.example", displayHost("https://www.meet.example/room?a=1"))
        assertEquals("meet.example", displayHost("https://meet.example:443/"))
        assertEquals("meet.example", displayHost("http://meet.example:80/"))
    }

    @Test
    fun a_name_before_the_host_is_not_the_site() {
        assertEquals("evil.example", displayHost("https://bank.example@evil.example/"))
    }
}
