package app.tools3d.headfit

import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.sin

/**
 * The marker collar: a paper strip of ArUco markers (4x4, ids 0 until [COUNT]) worn around the
 * neck, print side out, started at the throat and wrapped round towards the wearer's left.
 *
 * Collar frame (metres): Z up the neck's axis, X out of the throat (the way the face points), Y to
 * the wearer's left, origin on the axis at the height of the markers' centres. Read from outside,
 * the strip runs left to right, which on the neck is anticlockwise seen from above, so marker k's
 * centre sits at angle s_k / r from the throat.
 */
object Collar {
    const val COUNT = 18
    const val MARKER_MM = 20.0          // black square, edge to edge
    const val PITCH_MM = 26.0           // centre to centre along the strip
    const val STRIP_MM = 36.0           // strip height: markers plus a ruler band underneath
    const val MARKER_ABOVE_MM = 4.0     // white above the markers
    const val LENGTH_MM = COUNT * PITCH_MM

    /** Arc length (mm) of marker k's centre from the start of the strip. */
    fun arcMm(k: Int) = (k + 0.5) * PITCH_MM

    /**
     * The four corners of marker k in the collar frame (metres), in ArUco's order: top-left,
     * top-right, bottom-right, bottom-left as printed. The paper follows the neck, so corners sit
     * on the cylinder, not on a flat square.
     */
    fun corners(k: Int, circumferenceMm: Double): Array<DoubleArray> {
        val r = circumferenceMm / (2 * PI) / 1000.0
        val half = MARKER_MM / 2 / 1000.0
        val s = arcMm(k) / 1000.0
        fun at(arc: Double, z: Double): DoubleArray {
            val a = arc / r
            return doubleArrayOf(r * cos(a), r * sin(a), z)
        }
        return arrayOf(at(s - half, half), at(s + half, half), at(s + half, -half), at(s - half, -half))
    }

    /** Markers that are on the outside of the wrap (a short neck overlaps the strip's end over its start). */
    fun visibleCount(circumferenceMm: Double) = minOf(COUNT, (circumferenceMm / PITCH_MM).toInt())
}

/** One frame's collar pose: rotation (row-major 3x3) and translation taking collar-frame points to camera. */
class Pose(val r: DoubleArray, val t: DoubleArray) {
    /** Where the camera is, in the collar frame. */
    fun cameraInCollar(): DoubleArray = DoubleArray(3) { i -> -(r[i] * t[0] + r[3 + i] * t[1] + r[6 + i] * t[2]) }

    /**
     * Which way the camera sees the wearer from, degrees anticlockwise from straight ahead (0 = the
     * camera sees the face, 90 = the wearer's left side, 180 = the back of the head).
     */
    fun viewAngleDeg(): Double {
        val c = cameraInCollar()
        val a = Math.toDegrees(kotlin.math.atan2(c[1], c[0]))
        return if (a < 0) a + 360 else a
    }

    fun distance(): Double {
        val c = cameraInCollar()
        return kotlin.math.sqrt(c[0] * c[0] + c[1] * c[1] + c[2] * c[2])
    }

    /** Project a collar-frame point to pixels with intrinsics (fx, fy, cx, cy). */
    fun project(p: DoubleArray, k: DoubleArray): DoubleArray? {
        val x = r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + t[0]
        val y = r[3] * p[0] + r[4] * p[1] + r[5] * p[2] + t[1]
        val z = r[6] * p[0] + r[7] * p[1] + r[8] * p[2] + t[2]
        if (z <= 1e-6) return null
        return doubleArrayOf(k[0] * x / z + k[2], k[1] * y / z + k[3])
    }
}
