package app.tools3d.headfit

import kotlin.math.abs

/**
 * Which directions round the head have a good view yet: 36 slots of 10°. Fed every tracked frame,
 * it says when a slot gets its view, when the wearer turns too fast, each quarter of the way, and
 * when every slot is done. No Android here, so it is unit-tested on the desktop.
 */
class Coverage(val slots: Int = 36, val maxRateDegPerSec: Double = 30.0) {
    sealed class Event {
        data class Filled(val slot: Int, val count: Int) : Event()
        data class Quarter(val quarters: Int) : Event()
        object TooFast : Event()
        object Complete : Event()
        /** A whole turn has gone by but some slots are still empty (which ones, nearest first). */
        data class Missing(val slots: List<Int>) : Event()
    }

    val filled = BooleanArray(slots)
    var count = 0
        private set
    private var lastAngle = Double.NaN
    private var lastTime = 0.0
    private var rate = 0.0
    private var lastTooFast = -1e9
    private var turned = 0.0          // degrees turned since the start, either way
    private var nextMissingAt = 360.0

    val complete get() = count == slots
    val rateDegPerSec get() = rate

    fun slotOf(angleDeg: Double): Int = (((angleDeg % 360) + 360) % 360 / (360.0 / slots)).toInt().coerceIn(0, slots - 1)

    /**
     * A tracked frame at `angleDeg`, `tSec` seconds into the scan. `usable` frames (sharp, enough
     * markers) can fill a slot; returns what happened, for the sounds.
     */
    fun offer(angleDeg: Double, tSec: Double, usable: Boolean): List<Event> {
        val out = mutableListOf<Event>()
        if (!lastAngle.isNaN()) {
            var d = angleDeg - lastAngle
            if (d > 180) d -= 360
            if (d < -180) d += 360
            val dt = (tSec - lastTime).coerceAtLeast(1e-3)
            rate = 0.6 * rate + 0.4 * abs(d) / dt
            turned += abs(d)
        }
        lastAngle = angleDeg
        lastTime = tSec
        val tooFast = rate > maxRateDegPerSec
        if (tooFast && tSec - lastTooFast > 3.0) {
            out += Event.TooFast
            lastTooFast = tSec
        }
        val s = slotOf(angleDeg)
        if (usable && !tooFast && !filled[s]) {
            filled[s] = true
            count++
            out += Event.Filled(s, count)
            val q = count * 4 / slots
            if (q > (count - 1) * 4 / slots && count < slots) out += Event.Quarter(q)
            if (count == slots) out += Event.Complete
        }
        if (!complete && turned >= nextMissingAt) {
            nextMissingAt += 360.0
            out += Event.Missing(missingNear(s))
        }
        return out
    }

    /** Empty slots, nearest to `from` first. */
    fun missingNear(from: Int): List<Int> =
        (0 until slots).filter { !filled[it] }.sortedBy { minOf((it - from + slots) % slots, (from - it + slots) % slots) }

    /** "the left side", "the back"...: where a slot looks at the head from. */
    fun sideName(slot: Int): String {
        val a = (slot + 0.5) * 360.0 / slots
        return when {
            a < 30 || a >= 330 -> "the front"
            a < 150 -> if (a < 60) "the front left" else if (a < 120) "the left side" else "the back left"
            a < 210 -> "the back"
            else -> if (a < 240) "the back right" else if (a < 300) "the right side" else "the front right"
        }
    }
}
