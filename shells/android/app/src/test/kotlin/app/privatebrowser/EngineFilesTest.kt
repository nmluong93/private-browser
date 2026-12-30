package app.privatebrowser

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class EngineFilesTest {
    @get:Rule
    val folder = TemporaryFolder()
    private val root get() = folder.root
    private val journal get() = File(root, "mozilla/p.default/cookies.sqlite-wal")
    private val cached get() = File(root, "cache/p.default/cache2/doomed/1")
    private val files get() =
        EngineFiles(listOf(File(root, "mozilla"), File(root, "cache")), File(root, "mark"))

    @Before
    fun browse() {
        for (file in listOf(journal, cached)) {
            file.parentFile?.mkdirs()
            file.writeText("a page")
        }
    }

    @Test
    fun files_stay_until_they_are_marked() {
        assertNull(files.eraseIfMarked())
        assertTrue(journal.exists() && cached.exists())
    }

    @Test
    fun regression_a_burn_erases_what_the_engine_only_forgot() {
        files.eraseBeforeNextStart(EngineFiles.Reason.BURN)
        assertEquals("a burn that was cut short ends here", true, files.eraseIfMarked())
        assertFalse(journal.exists() || cached.exists())
        assertNull("only once", files.eraseIfMarked())
    }

    @Test
    fun clearing_on_exit_erases_quietly_and_can_be_turned_off() {
        files.eraseBeforeNextStart(EngineFiles.Reason.EXIT)
        assertNull("no message", files.eraseIfMarked())
        assertFalse(journal.exists())
        browse()
        files.eraseBeforeNextStart(EngineFiles.Reason.EXIT)
        files.keep()
        files.eraseIfMarked()
        assertTrue(journal.exists())
    }

    @Test
    fun a_waiting_burn_is_never_called_off() {
        files.eraseBeforeNextStart(EngineFiles.Reason.BURN)
        files.keep()
        assertEquals(true, files.eraseIfMarked())
    }
}
