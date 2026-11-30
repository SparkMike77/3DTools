package app.tools3d.headfit

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayOutputStream
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sqrt

class CarverTest {
    // An ellipsoid "head" in the collar frame: 190 mm front to back (X), 150 mm across (Y).
    private val a = 0.095; private val b = 0.075; private val c = 0.12; private val zc = 0.16

    /** A camera `dist` away at angle `deg` (0 = in front of the face), at the head's centre height, looking at it. */
    private fun cameraAt(deg: Double, dist: Double): Pose {
        val th = Math.toRadians(deg)
        val pos = doubleArrayOf(dist * cos(th), dist * sin(th), zc)
        val fwd = doubleArrayOf(-cos(th), -sin(th), 0.0)          // camera z
        val down = doubleArrayOf(0.0, 0.0, -1.0)                  // camera y
        val right = doubleArrayOf(                                 // camera x = y cross z
            down[1] * fwd[2] - down[2] * fwd[1], down[2] * fwd[0] - down[0] * fwd[2], down[0] * fwd[1] - down[1] * fwd[0])
        val r = doubleArrayOf(*right, *down, *fwd)
        val t = DoubleArray(3) { i -> -(r[3 * i] * pos[0] + r[3 * i + 1] * pos[1] + r[3 * i + 2] * pos[2]) }
        return Pose(r, t)
    }

    private fun maskOf(pose: Pose, w: Int, h: Int, k: DoubleArray): ByteArray {
        val cam = pose.cameraInCollar()
        val r = pose.r
        val m = ByteArray(w * h)
        for (v in 0 until h) for (u in 0 until w) {
            // ray direction in the collar frame = R^T * ((u - cx) / fx, (v - cy) / fy, 1)
            val x = (u + 0.5 - k[2]) / k[0]; val y = (v + 0.5 - k[3]) / k[1]
            val d = DoubleArray(3) { i -> r[i] * x + r[3 + i] * y + r[6 + i] }
            val o = doubleArrayOf(cam[0] / a, cam[1] / b, (cam[2] - zc) / c)
            val e = doubleArrayOf(d[0] / a, d[1] / b, d[2] / c)
            val A = e[0] * e[0] + e[1] * e[1] + e[2] * e[2]
            val B = 2 * (o[0] * e[0] + o[1] * e[1] + o[2] * e[2])
            val C = o[0] * o[0] + o[1] * o[1] + o[2] * o[2] - 1
            if (B * B - 4 * A * C >= 0) m[v * w + u] = 1
        }
        return m
    }

    @Test
    fun poseKnowsWhereTheCameraIs() {
        val p = cameraAt(90.0, 1.0)
        assertEquals(90.0, p.viewAngleDeg(), 1e-9)
        assertEquals(sqrt(1.0 + zc * zc), p.distance(), 1e-9)
        val px = p.project(doubleArrayOf(0.0, 0.0, zc), doubleArrayOf(600.0, 600.0, 300.0, 400.0))!!
        assertEquals(300.0, px[0], 1e-9); assertEquals(400.0, px[1], 1e-9)
    }

    @Test
    fun carvesAnEllipsoidHead() {
        val w = 600; val h = 800; val k = doubleArrayOf(900.0, 900.0, 300.0, 400.0)
        val views = (0 until 36).map { i ->
            val p = cameraAt(i * 10.0 + 5, 1.0)
            View(maskOf(p, w, h, k), w, h, k, p)
        }
        val mesh = Carver.carve(views, voxelMm = 2.5)
        // closed: every edge used exactly twice, once each way
        val edges = HashMap<Long, Int>()
        val t = mesh.triangles
        for (i in 0 until mesh.triangleCount) for (e in 0..2) {
            val p = t[3 * i + e].toLong(); val q = t[3 * i + (e + 1) % 3].toLong()
            edges.merge(p * 10_000_000 + q, 1, Int::plus)
        }
        for ((key, n) in edges) {
            assertEquals(1, n)
            assertTrue(edges.containsKey((key % 10_000_000) * 10_000_000 + key / 10_000_000))
        }
        val vol = mesh.volume() / 1e9                                   // mm^3 -> m^3
        val exact = 4.0 / 3 * PI * a * b * c
        assertEquals(1.0, vol / exact, 0.06)
        val size = Carver.measure(mesh)
        val h2 = ((a - b) / (a + b)).pow(2)                             // Ramanujan's ellipse perimeter
        val perimeter = PI * (a + b) * (1 + 3 * h2 / (10 + sqrt(4 - 3 * h2))) * 1000
        assertEquals(perimeter, size.circumference, 8.0)
        assertEquals(190.0, size.length, 6.0)
        assertEquals(150.0, size.breadth, 6.0)
        assertEquals("intermediate oval", size.form)                    // 150 / 190 = 0.79
        val out = ByteArrayOutputStream()
        mesh.writeStl(out)
        assertEquals(84 + 50 * mesh.triangleCount, out.size())
    }

    @Test
    fun collarCornersSitOnTheNeck() {
        val circ = 380.0
        val r = circ / (2 * PI) / 1000
        for (k in 0 until Collar.COUNT) for (p in Collar.corners(k, circ)) {
            assertEquals(r, sqrt(p[0] * p[0] + p[1] * p[1]), 1e-12)
        }
        // the first marker's centre is just left of the throat (positive Y)
        val c0 = Collar.corners(0, circ)
        assertTrue((c0[0][1] + c0[1][1]) / 2 > 0)
        assertEquals(14, Collar.visibleCount(circ))
    }
}
