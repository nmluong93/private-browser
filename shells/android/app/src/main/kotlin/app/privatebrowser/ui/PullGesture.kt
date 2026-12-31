package app.privatebrowser.ui

import kotlin.math.abs

/**
 * Tells pulling a page down from every other touch. It pulls only when one
 * finger moves down at once and the page, asked through [atTop], has nothing
 * left to scroll there and does not want the touch for itself.
 *
 * @param slop how far a finger moves, in pixels, before it is more than a tap
 * @param threshold how far the indicator comes down before letting go reloads
 * @param holdMs a finger that rests this long selects text instead
 */
internal class PullGesture(
    private val slop: Float,
    private val threshold: Float,
    private val holdMs: Long,
) {
    private enum class State { OVER, UNDECIDED, DOWNWARD, PULLING }

    private var state = State.OVER
    private var startX = 0f
    private var startY = 0f

    /** When the touch began; it also tells one touch from the next. */
    var startedAt = 0L
        private set

    /** The page's answer. It can come after the finger has moved. */
    var atTop = false

    val pulling get() = state == State.PULLING

    /** How far the indicator is out: at 1, letting go reloads. */
    var fraction = 0f
        private set

    fun down(x: Float, y: Float, at: Long) {
        state = State.UNDECIDED
        startX = x
        startY = y
        startedAt = at
        atTop = false
        fraction = 0f
    }

    fun move(x: Float, y: Float, at: Long) {
        if (state == State.UNDECIDED) decide(x - startX, y - startY, at - startedAt)
        if (state == State.DOWNWARD && atTop) {
            state = State.PULLING
            startY = y // no jump, however late the answer came
        }
        if (state == State.PULLING) fraction = resisted((y - startY) * DRAG / threshold)
    }

    /** The touch ended, or became something else. */
    fun end() {
        state = State.OVER
    }

    private fun decide(dx: Float, dy: Float, after: Long) {
        if (after >= holdMs) state = State.OVER
        else if (maxOf(abs(dx), abs(dy)) >= slop) {
            state = if (dy > abs(dx)) State.DOWNWARD else State.OVER
        }
    }

    /** Past the threshold it gets harder to pull, and stops at twice that. */
    private fun resisted(pull: Float): Float {
        if (pull <= 1f) return maxOf(0f, pull)
        val over = minOf(pull - 1f, 2f)
        return 1f + over - over * over / 4
    }

    private companion object {
        /** The indicator moves half as far as the finger, as Material does. */
        const val DRAG = 0.5f
    }
}
