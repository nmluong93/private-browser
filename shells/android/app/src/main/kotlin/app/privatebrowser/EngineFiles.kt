package app.privatebrowser

import java.io.File

/**
 * Gecko's own files. Gecko forgets a cookie or a cached page when told to,
 * but old copies stay in its database's journal and in deleted cache
 * entries for days. Only deleting the files really erases them, and Gecko
 * needs a new process after that.
 *
 * [mark] says that the files must go before Gecko starts next. It is set
 * before a Burn, so one that was cut short is finished, and stays while
 * the user clears everything on exit. [trash] is on the same disk: moving
 * there is quick, and every start empties it in the background.
 */
class EngineFiles(
    private val folders: List<File>,
    private val mark: File,
    private val trash: File,
) {
    enum class Reason { BURN, EXIT }

    fun eraseBeforeNextStart(reason: Reason) {
        // A Burn still waiting is the stronger promise.
        if (reason() != Reason.BURN) mark.writeText(reason.name)
    }

    /** Clearing on exit was turned off. A Burn still waiting stays. */
    fun keep() {
        if (reason() == Reason.EXIT) mark.delete()
    }

    /**
     * Only before Gecko starts, and quick; [emptyTrash] does the rest.
     * Returns whether the Burn that ended here worked, or null when there
     * was none.
     */
    fun eraseIfMarked(): Boolean? {
        val reason = reason() ?: return null
        // On failure the mark stays, and the next start tries again.
        val erased = discard() && mark.delete()
        return erased.takeIf { reason == Reason.BURN }
    }

    /** Erase now. Returns whether nothing is left. */
    fun erase(): Boolean = discard() and emptyTrash()

    fun emptyTrash(): Boolean = trash.deleteRecursively()

    private fun discard(): Boolean {
        trash.mkdirs()
        return folders.filter { it.exists() }.map { folder ->
            val files = folder.listFiles() ?: return@map false
            files.map { file ->
                file.renameTo(File(trash, "${System.nanoTime()}-${file.name}")) ||
                    file.deleteRecursively()
            }.all { it }
        }.all { it }
    }

    // An unreadable mark counts as the stronger reason.
    private fun reason(): Reason? {
        if (!mark.exists()) return null
        val text = runCatching { mark.readText() }.getOrNull()
        return if (text == Reason.EXIT.name) Reason.EXIT else Reason.BURN
    }
}
