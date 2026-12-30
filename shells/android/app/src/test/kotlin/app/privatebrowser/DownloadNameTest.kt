package app.privatebrowser

import org.junit.Assert.assertEquals
import org.junit.Test

class DownloadNameTest {
    private val page = "https://a.example/x"

    @Test
    fun the_sites_name_is_used_without_any_path() {
        assertEquals("passwd", DownloadName.from("attachment; filename=\"../../etc/passwd\"", page))
        assertEquals("a b.pdf", DownloadName.from("attachment; filename=\"a b.pdf\"", page))
    }

    @Test
    fun without_a_name_the_address_gives_one() {
        assertEquals("file.zip", DownloadName.from(null, "https://a.example/d/file.zip?token=1#x"))
        assertEquals("download", DownloadName.from(null, "https://a.example/"))
    }

    @Test
    fun hidden_and_very_long_names_are_tamed() {
        assertEquals("bashrc", DownloadName.from("attachment; filename=.bashrc", page))
        val long = DownloadName.from("attachment; filename=${"a".repeat(500)}.pdf", page)
        assertEquals(120, long.length)
        assertEquals(".pdf", long.takeLast(4))
    }
}
