package app.tools3d.headfit

import java.io.DataOutputStream
import java.io.OutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.hypot
import kotlin.math.max

/**
 * One view of the head: who's-the-head mask (row-major, nonzero = head) of a w x h image, the
 * camera intrinsics for that image (fx, fy, cx, cy) and the collar pose.
 */
class View(val mask: ByteArray, val w: Int, val h: Int, val k: DoubleArray, val pose: Pose)

class HeadMesh(val vertices: FloatArray, val triangles: IntArray) {
    val vertexCount get() = vertices.size / 3
    val triangleCount get() = triangles.size / 3

    /** Binary STL. */
    fun writeStl(out: OutputStream) {
        val n = triangleCount
        val buf = ByteBuffer.allocate(84 + 50 * n).order(ByteOrder.LITTLE_ENDIAN)
        val header = "HeadFit scan".toByteArray()
        buf.put(header).put(ByteArray(80 - header.size)).putInt(n)
        for (t in 0 until n) {
            val a = triangles[3 * t] * 3
            val b = triangles[3 * t + 1] * 3
            val c = triangles[3 * t + 2] * 3
            val ux = vertices[b] - vertices[a]; val uy = vertices[b + 1] - vertices[a + 1]; val uz = vertices[b + 2] - vertices[a + 2]
            val vx = vertices[c] - vertices[a]; val vy = vertices[c + 1] - vertices[a + 1]; val vz = vertices[c + 2] - vertices[a + 2]
            var nx = uy * vz - uz * vy; var ny = uz * vx - ux * vz; var nz = ux * vy - uy * vx
            val l = kotlin.math.sqrt(nx * nx + ny * ny + nz * nz)
            if (l > 0) { nx /= l; ny /= l; nz /= l }
            buf.putFloat(nx).putFloat(ny).putFloat(nz)
            for (v in intArrayOf(a, b, c)) buf.putFloat(vertices[v]).putFloat(vertices[v + 1]).putFloat(vertices[v + 2])
            buf.putShort(0)
        }
        DataOutputStream(out).write(buf.array())
    }

    fun volume(): Double {
        var v = 0.0
        for (t in 0 until triangleCount) {
            val a = triangles[3 * t] * 3; val b = triangles[3 * t + 1] * 3; val c = triangles[3 * t + 2] * 3
            v += (vertices[a] * (vertices[b + 1] * vertices[c + 2] - vertices[b + 2] * vertices[c + 1]) -
                vertices[a + 1] * (vertices[b] * vertices[c + 2] - vertices[b + 2] * vertices[c]) +
                vertices[a + 2] * (vertices[b] * vertices[c + 1] - vertices[b + 1] * vertices[c])).toDouble()
        }
        return v / 6
    }
}

/** Head measurements as a helmet fitter takes them, mm; `form` from breadth / length. */
data class HeadSize(val circumference: Double, val length: Double, val breadth: Double, val atHeight: Double, val height: Double) {
    val ratio get() = breadth / length
    val form get() = when {
        ratio < 0.76 -> "long oval"
        ratio < 0.81 -> "intermediate oval"
        else -> "round oval"
    }
}

object Carver {
    /**
     * The head as the volume every view's outline agrees on (shape from silhouettes), meshed and
     * smoothed. Output in mm, Z up, the face towards -Y (as 3D printing software expects), the
     * bottom cut flat just above the collar.
     *
     * `misses`: a voxel may fall outside this many outlines and still count (one bad mask
     * shouldn't bite a chunk out of the head).
     */
    fun carve(views: List<View>, voxelMm: Double = 2.5, misses: Int = 1, progress: (Double) -> Unit = {}): HeadMesh {
        val s = voxelMm / 1000.0
        val x0 = -0.15; val y0 = -0.15
        val z0 = (Collar.MARKER_MM / 2 + 6) / 1000.0     // a little above the collar's top edge
        val nx = (0.30 / s).toInt() + 1
        val ny = nx
        val nz = ((0.36 - z0) / s).toInt() + 1
        val miss = ByteArray(nx * ny * nz)
        for ((vi, v) in views.withIndex()) {
            val r = v.pose.r; val t = v.pose.t; val k = v.k
            for (iz in 0 until nz) {
                val z = z0 + iz * s
                for (iy in 0 until ny) {
                    val y = y0 + iy * s
                    // camera-frame coordinates step linearly along x
                    var cx = r[1] * y + r[2] * z + t[0] + r[0] * x0
                    var cy = r[4] * y + r[5] * z + t[1] + r[3] * x0
                    var cz = r[7] * y + r[8] * z + t[2] + r[6] * x0
                    val dx = r[0] * s; val dy = r[3] * s; val dz = r[6] * s
                    var idx = (iz * ny + iy) * nx
                    for (ix in 0 until nx) {
                        if (cz > 1e-4) {
                            val u = (k[0] * cx / cz + k[2]).toInt()
                            val w = (k[1] * cy / cz + k[3]).toInt()
                            // Outside the picture: unknown, not a miss.
                            if (u in 0 until v.w && w in 0 until v.h && v.mask[w * v.w + u].toInt() == 0) {
                                if (miss[idx] < 120) miss[idx]++
                            }
                        }
                        cx += dx; cy += dy; cz += dz; idx++
                    }
                }
            }
            progress(0.7 * (vi + 1) / views.size)
        }
        // Occupancy, blurred once so the surface is smooth rather than voxel steps.
        val occ = FloatArray(nx * ny * nz) { if (miss[it] <= misses) 1f else 0f }
        val field = blur(occ, nx, ny, nz)
        progress(0.8)
        val mesh = surfaceNets(field, nx, ny, nz, 0.5f)
        progress(0.9)
        smooth(mesh, 4)
        // grid index -> collar metres -> mm, then turn so the face looks along -Y: (x, y, z) -> (y, -x, z)
        val v = mesh.vertices
        for (i in 0 until v.size / 3) {
            val gx = x0 + v[3 * i] * s; val gy = y0 + v[3 * i + 1] * s; val gz = z0 + v[3 * i + 2] * s
            v[3 * i] = (gy * 1000).toFloat()
            v[3 * i + 1] = (-gx * 1000).toFloat()
            v[3 * i + 2] = ((gz - z0) * 1000).toFloat()
        }
        progress(1.0)
        return mesh
    }

    private fun blur(a: FloatArray, nx: Int, ny: Int, nz: Int): FloatArray {
        var src = a
        for (axis in 0 until 3) {
            val dst = FloatArray(src.size)
            val step = when (axis) { 0 -> 1; 1 -> nx; else -> nx * ny }
            val n = when (axis) { 0 -> nx; 1 -> ny; else -> nz }
            for (i in src.indices) {
                val c = when (axis) { 0 -> i % nx; 1 -> (i / nx) % ny; else -> i / (nx * ny) }
                var sum = 2 * src[i]
                sum += if (c > 0) src[i - step] else 0f
                sum += if (c < n - 1) src[i + step] else 0f
                dst[i] = sum / 4
            }
            src = dst
        }
        return src
    }

    /**
     * Naive surface nets: a vertex in each cell the surface passes through (the mean of where it
     * crosses the cell's edges), a quad across each grid edge it crosses. The field is taken as 0
     * outside the grid, so the surface always closes.
     */
    fun surfaceNets(f: FloatArray, nx: Int, ny: Int, nz: Int, iso: Float): HeadMesh {
        fun at(x: Int, y: Int, z: Int): Float =
            if (x < 0 || y < 0 || z < 0 || x >= nx || y >= ny || z >= nz) 0f else f[(z * ny + y) * nx + x]
        // Cells run from -1 to n-1 in each axis (cell c spans samples c..c+1).
        val cx = nx + 1; val cy = ny + 1; val cz = nz + 1
        val cellVert = IntArray(cx * cy * cz) { -1 }
        val verts = ArrayList<Float>()
        val corner = FloatArray(8)
        for (z in -1 until nz) for (y in -1 until ny) for (x in -1 until nx) {
            var mask = 0
            for (c in 0 until 8) {
                corner[c] = at(x + (c and 1), y + (c shr 1 and 1), z + (c shr 2 and 1))
                if (corner[c] > iso) mask = mask or (1 shl c)
            }
            if (mask == 0 || mask == 255) continue
            var sx = 0f; var sy = 0f; var sz = 0f; var n = 0
            for ((a, b) in EDGES) {
                val fa = corner[a]; val fb = corner[b]
                if ((fa > iso) == (fb > iso)) continue
                val t = (iso - fa) / (fb - fa)
                sx += (a and 1) + t * ((b and 1) - (a and 1))
                sy += (a shr 1 and 1) + t * ((b shr 1 and 1) - (a shr 1 and 1))
                sz += (a shr 2 and 1) + t * ((b shr 2 and 1) - (a shr 2 and 1))
                n++
            }
            cellVert[((z + 1) * cy + (y + 1)) * cx + (x + 1)] = verts.size / 3
            verts += x + sx / n; verts += y + sy / n; verts += z + sz / n
        }
        fun cell(x: Int, y: Int, z: Int) = cellVert[((z + 1) * cy + (y + 1)) * cx + (x + 1)]
        val tris = ArrayList<Int>()
        fun quad(a: Int, b: Int, c: Int, d: Int, flip: Boolean) {
            if (a < 0 || b < 0 || c < 0 || d < 0) return
            if (!flip) { tris += a; tris += b; tris += c; tris += a; tris += c; tris += d }
            else { tris += a; tris += c; tris += b; tris += a; tris += d; tris += c }
        }
        for (z in -1..nz) for (y in -1..ny) for (x in -1..nx) {
            val inside = at(x, y, z) > iso
            // edge to +x: shared by cells (x, y-1..y, z-1..z)
            if (x < nx && y >= 0 && z >= 0 && (at(x + 1, y, z) > iso) != inside && y <= ny - 1 && z <= nz - 1)
                quad(cell(x, y - 1, z - 1), cell(x, y, z - 1), cell(x, y, z), cell(x, y - 1, z), !inside)
            if (y < ny && x >= 0 && z >= 0 && (at(x, y + 1, z) > iso) != inside && x <= nx - 1 && z <= nz - 1)
                quad(cell(x - 1, y, z - 1), cell(x - 1, y, z), cell(x, y, z), cell(x, y, z - 1), !inside)
            if (z < nz && x >= 0 && y >= 0 && (at(x, y, z + 1) > iso) != inside && x <= nx - 1 && y <= ny - 1)
                quad(cell(x - 1, y - 1, z), cell(x, y - 1, z), cell(x, y, z), cell(x - 1, y, z), !inside)
        }
        return HeadMesh(verts.toFloatArray(), tris.toIntArray())
    }

    private val EDGES = arrayOf(
        0 to 1, 2 to 3, 4 to 5, 6 to 7, 0 to 2, 1 to 3, 4 to 6, 5 to 7, 0 to 4, 1 to 5, 2 to 6, 3 to 7,
    )

    /** Taubin smoothing (shrink-free): alternate Laplacian steps of +0.5 and -0.53. */
    fun smooth(m: HeadMesh, iterations: Int) {
        val n = m.vertexCount
        val nbr = Array(n) { HashSet<Int>(8) }
        val t = m.triangles
        for (i in 0 until m.triangleCount) {
            val a = t[3 * i]; val b = t[3 * i + 1]; val c = t[3 * i + 2]
            nbr[a] += b; nbr[a] += c; nbr[b] += a; nbr[b] += c; nbr[c] += a; nbr[c] += b
        }
        val v = m.vertices
        val tmp = FloatArray(v.size)
        repeat(iterations * 2) { pass ->
            val lam = if (pass % 2 == 0) 0.5f else -0.53f
            for (i in 0 until n) {
                val ns = nbr[i]
                if (ns.isEmpty()) { for (d in 0..2) tmp[3 * i + d] = v[3 * i + d]; continue }
                var sx = 0f; var sy = 0f; var sz = 0f
                for (j in ns) { sx += v[3 * j]; sy += v[3 * j + 1]; sz += v[3 * j + 2] }
                val k = 1f / ns.size
                tmp[3 * i] = v[3 * i] + lam * (sx * k - v[3 * i])
                tmp[3 * i + 1] = v[3 * i + 1] + lam * (sy * k - v[3 * i + 1])
                tmp[3 * i + 2] = v[3 * i + 2] + lam * (sz * k - v[3 * i + 2])
            }
            System.arraycopy(tmp, 0, v, 0, v.size)
        }
    }

    /**
     * Circumference (a tape round the head, so the convex hull of the slice), length (front to
     * back) and breadth (side to side) at the widest slice of the cranium: searched between 60 and
     * 130 mm below the top of the head, where a helmet sits.
     */
    fun measure(m: HeadMesh): HeadSize {
        val v = m.vertices
        var top = -Float.MAX_VALUE
        for (i in 0 until m.vertexCount) top = max(top, v[3 * i + 2])
        var best = HeadSize(0.0, 0.0, 0.0, 0.0, top.toDouble())
        var z = top - 60.0
        while (z >= top - 130.0 && z > 0) {
            val pts = slice(m, z)
            if (pts.size >= 6) {
                val hull = convexHull(pts)
                var per = 0.0
                for (i in hull.indices) {
                    val a = hull[i]; val b = hull[(i + 1) % hull.size]
                    per += hypot(b[0] - a[0], b[1] - a[1])
                }
                if (per > best.circumference) {
                    val xs = hull.map { it[0] }; val ys = hull.map { it[1] }
                    best = HeadSize(per, ys.max() - ys.min(), xs.max() - xs.min(), z, top.toDouble())
                }
            }
            z -= 2.0
        }
        return best
    }

    fun slice(m: HeadMesh, z: Double): List<DoubleArray> {
        val v = m.vertices; val t = m.triangles
        val out = ArrayList<DoubleArray>()
        for (i in 0 until m.triangleCount) {
            val ids = intArrayOf(t[3 * i], t[3 * i + 1], t[3 * i + 2])
            for (e in 0..2) {
                val a = ids[e] * 3; val b = ids[(e + 1) % 3] * 3
                val za = v[a + 2] - z; val zb = v[b + 2] - z
                if ((za > 0) == (zb > 0)) continue
                val f = za / (za - zb)
                out += doubleArrayOf(v[a] + f * (v[b] - v[a]), v[a + 1] + f * (v[b + 1] - v[a + 1]))
            }
        }
        return out
    }

    /** Andrew's monotone chain, counter-clockwise. */
    fun convexHull(p: List<DoubleArray>): List<DoubleArray> {
        val s = p.sortedWith(compareBy({ it[0] }, { it[1] }))
        fun cross(o: DoubleArray, a: DoubleArray, b: DoubleArray) = (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
        val lower = ArrayList<DoubleArray>()
        for (q in s) { while (lower.size >= 2 && cross(lower[lower.size - 2], lower.last(), q) <= 0) lower.removeAt(lower.size - 1); lower += q }
        val upper = ArrayList<DoubleArray>()
        for (q in s.asReversed()) { while (upper.size >= 2 && cross(upper[upper.size - 2], upper.last(), q) <= 0) upper.removeAt(upper.size - 1); upper += q }
        lower.removeAt(lower.size - 1); upper.removeAt(upper.size - 1)
        return lower + upper
    }
}
