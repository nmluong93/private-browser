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
 * the user clears everything on exit.
 */
class EngineFiles(private val folders: List<File>, private val mark: File) {
    enum class Reason { BURN, EXIT }

    fun eraseBeforeNextStart(reason: Reason) = mark.writeText(reason.name)

    /** Clearing on exit was turned off. A Burn still waiting stays. */
    fun keep() {
        if (reason() == Reason.EXIT) mark.delete()
    }

    /**
     * Only before Gecko starts. Returns whether the Burn that ended here
     * worked, or null when there was none.
     */
    fun eraseIfMarked(): Boolean? {
        val reason = reason() ?: return null
        // On failure the mark stays, and the next start tries again.
        val erased = erase() && mark.delete()
        return erased.takeIf { reason == Reason.BURN }
    }

    /** Returns whether nothing is left. */
    fun erase(): Boolean = folders
        .flatMap { it.listFiles().orEmpty().toList() }
        .map { it.deleteRecursively() }
        .all { it }

    // An unreadable mark counts as the stronger reason.
    private fun reason(): Reason? {
        if (!mark.exists()) return null
        val text = runCatching { mark.readText() }.getOrNull()
        return if (text == Reason.EXIT.name) Reason.EXIT else Reason.BURN
    }
}
