package app.privatebrowser.adapters

/**
 * Questions that wait for the filter rules after a cold start. Past [limit]
 * a question is refused at once: nothing loads unfiltered because many
 * requests came early.
 */
internal class HeldQuestions<T>(private val limit: Int) {
    private val waiting = ArrayDeque<(T) -> Unit>()

    fun hold(ask: (T) -> Unit, refuse: () -> Unit) {
        if (waiting.size < limit) waiting.addLast(ask) else refuse()
    }

    /** Ask everything that waited, oldest first. */
    fun release(answers: T) {
        while (waiting.isNotEmpty()) waiting.removeFirst()(answers)
    }
}
