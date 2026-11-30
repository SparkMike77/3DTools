package app.tools3d.headfit

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CoverageTest {
    @Test
    fun aSteadyTurnFillsEverySlot() {
        val c = Coverage()
        val events = mutableListOf<Coverage.Event>()
        var t = 0.0
        var a = 0.0
        while (t < 30 && !c.complete) {           // 15 degrees a second, 10 frames a second
            events += c.offer(a, t, usable = true)
            a = (a + 1.5) % 360; t += 0.1
        }
        assertTrue(c.complete)
        assertEquals(36, events.count { it is Coverage.Event.Filled })
        assertEquals(listOf(1, 2, 3), events.filterIsInstance<Coverage.Event.Quarter>().map { it.quarters })
        assertEquals(1, events.count { it == Coverage.Event.Complete })
        assertFalse(events.any { it == Coverage.Event.TooFast })
    }

    @Test
    fun turningTooFastFillsNothingAndSaysSo() {
        val c = Coverage()
        val events = mutableListOf<Coverage.Event>()
        var t = 0.0
        for (i in 0 until 40) { events += c.offer((i * 6.0) % 360, t, true); t += 0.1 }   // 60 degrees a second
        assertTrue(events.contains(Coverage.Event.TooFast))
        assertTrue(c.count < 5)
    }

    @Test
    fun aFullTurnWithGapsSaysWhatIsMissing() {
        val c = Coverage()
        val events = mutableListOf<Coverage.Event>()
        var t = 0.0
        for (i in 0..240) {
            val a = (i * 1.5) % 360
            events += c.offer(a, t, usable = a !in 170.0..200.0)   // the back of the head never sharp
            t += 0.1
        }
        val missing = events.filterIsInstance<Coverage.Event.Missing>().first().slots
        assertEquals(setOf(17, 18, 19), missing.toSet())
        assertEquals("the back", c.sideName(18))
        assertEquals("the left side", c.sideName(9))
    }
}
