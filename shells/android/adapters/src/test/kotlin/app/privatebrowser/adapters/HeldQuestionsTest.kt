package app.privatebrowser.adapters

import org.junit.Assert.assertEquals
import org.junit.Test

class HeldQuestionsTest {
    private val log = mutableListOf<String>()

    private fun HeldQuestions<String>.ask(name: String) =
        hold({ log += "$name $it" }, { log += "$name refused" })

    @Test
    fun questions_wait_for_the_rules_in_order() {
        val held = HeldQuestions<String>(10)
        held.ask("a")
        held.ask("b")
        assertEquals(emptyList<String>(), log)
        held.release("filtered")
        assertEquals(listOf("a filtered", "b filtered"), log)
    }

    @Test
    fun regression_too_many_early_requests_are_refused_not_let_through() {
        val held = HeldQuestions<String>(1)
        held.ask("a")
        held.ask("b")
        assertEquals(listOf("b refused"), log)
        held.release("filtered")
        assertEquals(listOf("b refused", "a filtered"), log)
    }
}
