package app.privatebrowser

import app.privatebrowser.ui.PullGesture
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PullGestureTest {
    private val gesture = PullGesture(slop = 10f, threshold = 100f, holdMs = 400)

    private fun touch(atTop: Boolean = true) {
        gesture.down(50f, 50f, at = 1_000)
        gesture.atTop = atTop
    }

    @Test
    fun pulling_down_at_the_top_brings_the_indicator_out_with_the_finger() {
        touch()
        gesture.move(50f, 55f, 1_010)
        assertFalse("still a tap", gesture.pulling)
        gesture.move(50f, 60f, 1_020)
        assertTrue(gesture.pulling)
        assertEquals(0f, gesture.fraction)
        gesture.move(50f, 160f, 1_030)
        assertEquals(0.5f, gesture.fraction)
        gesture.move(50f, 260f, 1_040)
        assertEquals(1f, gesture.fraction)
        gesture.move(50f, 80f, 1_050)
        assertEquals("back up: letting go does nothing", 0.1f, gesture.fraction, 0.001f)
        gesture.move(50f, 0f, 1_060)
        assertEquals(0f, gesture.fraction)
    }

    @Test
    fun the_indicator_never_comes_out_further_than_twice_the_threshold() {
        touch()
        gesture.move(50f, 60f, 1_010)
        gesture.move(50f, 10_000f, 1_020)
        assertEquals(2f, gesture.fraction)
    }

    @Test
    fun a_page_that_can_scroll_up_or_wants_the_touch_is_not_pulled() {
        touch(atTop = false)
        gesture.move(50f, 300f, 1_010)
        assertFalse(gesture.pulling)
    }

    @Test
    fun a_late_answer_starts_the_pull_where_the_finger_is() {
        touch(atTop = false)
        gesture.move(50f, 150f, 1_010)
        gesture.atTop = true
        gesture.move(50f, 160f, 1_020)
        assertTrue(gesture.pulling)
        assertEquals(0f, gesture.fraction)
    }

    @Test
    fun scrolling_down_or_sideways_first_never_becomes_a_pull() {
        for ((x, y) in listOf(50f to 30f, 80f to 55f, 80f to 80f)) {
            touch()
            gesture.move(x, y, 1_010)
            gesture.move(50f, 300f, 1_020)
            assertFalse("after $x, $y", gesture.pulling)
        }
    }

    @Test
    fun a_finger_that_rested_selects_text_and_does_not_pull() {
        touch()
        gesture.move(50f, 100f, 1_400)
        assertFalse(gesture.pulling)
    }

    @Test
    fun a_touch_that_ended_pulls_no_more_and_the_next_asks_the_page_again() {
        touch()
        gesture.move(50f, 260f, 1_010)
        gesture.end()
        gesture.move(50f, 270f, 1_020)
        assertFalse(gesture.pulling)
        gesture.down(50f, 50f, at = 2_000)
        gesture.move(50f, 260f, 2_010)
        assertFalse(gesture.pulling)
        assertEquals(0f, gesture.fraction)
    }
}
