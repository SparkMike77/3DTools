package app.tools3d.headfit

import android.graphics.Rect
import android.hardware.camera2.CameraCharacteristics
import org.opencv.calib3d.Calib3d
import org.opencv.core.CvType
import org.opencv.core.Mat
import org.opencv.core.MatOfDouble
import org.opencv.core.MatOfPoint2f
import org.opencv.core.MatOfPoint3f
import org.opencv.core.Point
import org.opencv.core.Point3
import org.opencv.objdetect.ArucoDetector
import org.opencv.objdetect.DetectorParameters
import org.opencv.objdetect.Objdetect
import kotlin.math.hypot

/**
 * Finds the collar in a greyscale frame and solves where the camera is relative to it, from every
 * visible marker corner at once (more markers, steadier pose).
 */
class CollarTracker(var circumferenceMm: Double) {
    class Result(val pose: Pose?, val markers: Int, val reprojectionPx: Double, val markerPx: Double, val centres: List<DoubleArray>)

    private val detector = ArucoDetector(
        Objdetect.getPredefinedDictionary(Objdetect.DICT_4X4_50),
        DetectorParameters().apply { set_cornerRefinementMethod(Objdetect.CORNER_REFINE_SUBPIX) },
    )
    private var lastR: Mat? = null
    private var lastT: Mat? = null

    fun track(gray: Mat, k: DoubleArray): Result {
        val corners = ArrayList<Mat>()
        val ids = Mat()
        detector.detectMarkers(gray, corners, ids)
        val obj = ArrayList<Point3>()
        val img = ArrayList<Point>()
        val centres = ArrayList<DoubleArray>()
        var size = 0.0
        val visible = Collar.visibleCount(circumferenceMm)
        for (i in 0 until ids.rows()) {
            val id = ids.get(i, 0)[0].toInt()
            if (id >= visible) continue   // under the overlap, or not ours
            val c = corners[i]
            val pts = (0 until 4).map { j -> c.get(0, j).let { Point(it[0], it[1]) } }
            val model = Collar.corners(id, circumferenceMm)
            for (j in 0 until 4) {
                obj += Point3(model[j][0], model[j][1], model[j][2])
                img += pts[j]
            }
            size += hypot(pts[0].x - pts[2].x, pts[0].y - pts[2].y) / Math.sqrt(2.0)
            centres += doubleArrayOf(pts.sumOf { it.x } / 4, pts.sumOf { it.y } / 4)
        }
        val n = img.size / 4
        if (n < 2) {
            lastR = null; lastT = null
            return Result(null, n, Double.NaN, if (n > 0) size / n else 0.0, centres)
        }
        val o = MatOfPoint3f(*obj.toTypedArray())
        val p = MatOfPoint2f(*img.toTypedArray())
        val cam = Mat(3, 3, CvType.CV_64F).apply {
            put(0, 0, k[0], 0.0, k[2], 0.0, k[1], k[3], 0.0, 0.0, 1.0)
        }
        val dist = MatOfDouble()
        val rvec = lastR?.clone() ?: Mat()
        val tvec = lastT?.clone() ?: Mat()
        if (lastR == null) Calib3d.solvePnP(o, p, cam, dist, rvec, tvec, false, Calib3d.SOLVEPNP_SQPNP)
        Calib3d.solvePnP(o, p, cam, dist, rvec, tvec, true, Calib3d.SOLVEPNP_ITERATIVE)
        val proj = MatOfPoint2f()
        Calib3d.projectPoints(o, rvec, tvec, cam, dist, proj)
        val a = proj.toArray(); val b = p.toArray()
        var err = 0.0
        for (i in a.indices) err += hypot(a[i].x - b[i].x, a[i].y - b[i].y)
        err /= a.size
        val rm = Mat()
        Calib3d.Rodrigues(rvec, rm)
        val r = DoubleArray(9) { rm.get(it / 3, it % 3)[0] }
        val t = DoubleArray(3) { tvec.get(it, 0)[0] }
        lastR = rvec; lastT = tvec
        return Result(Pose(r, t), n, err, size / n, centres)
    }

    fun reset() { lastR = null; lastT = null }
}

/** Camera intrinsics (fx, fy, cx, cy) for frames from the camera, as delivered after turning upright. */
object Intrinsics {
    /**
     * `w` x `h`: the frame as the sensor delivers it (before turning); `zoom`: the zoom ratio in
     * use; `rotation`: how far the frame is turned to stand upright (0, 90, 180, 270).
     */
    fun of(chars: CameraCharacteristics, w: Int, h: Int, zoom: Float, rotation: Int): DoubleArray {
        val arr: Rect = chars.get(CameraCharacteristics.SENSOR_INFO_PRE_CORRECTION_ACTIVE_ARRAY_SIZE)
            ?: chars.get(CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE)!!
        val cal = chars.get(CameraCharacteristics.LENS_INTRINSIC_CALIBRATION)
        var fx: Double; var fy: Double; var cx: Double; var cy: Double
        if (cal != null && cal[0] > 0) {
            fx = cal[0].toDouble(); fy = cal[1].toDouble(); cx = cal[2].toDouble(); cy = cal[3].toDouble()
        } else {   // from the lens and sensor sizes
            val f = chars.get(CameraCharacteristics.LENS_INFO_AVAILABLE_FOCAL_LENGTHS)!![0]
            val phys = chars.get(CameraCharacteristics.SENSOR_INFO_PHYSICAL_SIZE)!!
            val pix = chars.get(CameraCharacteristics.SENSOR_INFO_PIXEL_ARRAY_SIZE)!!
            fx = f / phys.width * pix.width.toDouble(); fy = f / phys.height * pix.height.toDouble()
            cx = arr.width() / 2.0; cy = arr.height() / 2.0
        }
        // The frame shows the middle 1/zoom of the array, trimmed to the frame's shape.
        var rw = arr.width() / zoom.toDouble()
        var rh = arr.height() / zoom.toDouble()
        val aspect = w.toDouble() / h
        if (rw / rh > aspect) rw = rh * aspect else rh = rw / aspect
        val ox = (arr.width() - rw) / 2; val oy = (arr.height() - rh) / 2
        val s = w / rw
        fx *= s; fy *= s; cx = (cx - ox) * s; cy = (cy - oy) * s
        return when ((rotation % 360 + 360) % 360) {
            90 -> doubleArrayOf(fy, fx, h - cy, cx)
            180 -> doubleArrayOf(fx, fy, w - cx, h - cy)
            270 -> doubleArrayOf(fy, fx, cy, w - cx)
            else -> doubleArrayOf(fx, fy, cx, cy)
        }
    }
}
