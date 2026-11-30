package app.tools3d.headfit

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.RectF
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Size
import android.view.Gravity
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.OptIn
import androidx.camera.camera2.interop.Camera2CameraInfo
import androidx.camera.camera2.interop.ExperimentalCamera2Interop
import androidx.camera.core.Camera
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.core.resolutionselector.AspectRatioStrategy
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import org.opencv.android.OpenCVLoader
import org.opencv.android.Utils
import org.opencv.core.Core
import org.opencv.core.Mat
import org.opencv.core.MatOfDouble
import org.opencv.core.Rect
import org.opencv.imgproc.Imgproc
import java.util.concurrent.Executors
import kotlin.math.roundToInt

/**
 * The spin scan: phone on a tripod, rear camera, the wearer turning on a swivel chair. Everything
 * the wearer needs to know comes as sound: a chirp per 10° slot captured, a double chirp each
 * quarter, a low buzz for too fast or a lost collar, and spoken words to start and finish.
 */
class ScanActivity : ComponentActivity() {
    private enum class State { LOOKING, COUNTDOWN, SCANNING, CARVING, DONE }

    private lateinit var preview: PreviewView
    private lateinit var ring: RingView
    private lateinit var results: LinearLayout
    private lateinit var resultText: TextView
    private lateinit var cues: Cues
    private lateinit var segmenter: Segmenter
    private lateinit var tracker: CollarTracker
    private lateinit var store: ScanStore
    private var coverage = Coverage()
    private val worker = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())
    private var camera: Camera? = null
    private var chars: CameraCharacteristics? = null

    @Volatile private var state = State.LOOKING
    private val views = ArrayList<View>()
    private val sharpness = ArrayDeque<Double>()
    private var t0 = SystemClock.elapsedRealtime()
    private var stableSince = -1.0
    private var lostSince = -1.0
    private var lastLostWarning = -100.0
    private var lastFramingTip = -100.0

    private val askCamera = registerForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        if (ok) startCamera() else { finish() }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        OpenCVLoader.initLocal()
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        val prefs = getSharedPreferences("headfit", Context.MODE_PRIVATE)
        tracker = CollarTracker(prefs.getFloat("neck_mm", 380f).toDouble())
        cues = Cues(this)
        segmenter = Segmenter(this)
        store = ScanStore.create(this).apply { circumferenceMm = tracker.circumferenceMm }

        preview = PreviewView(this).apply { scaleType = PreviewView.ScaleType.FILL_CENTER }
        ring = RingView(this)
        results = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.argb(225, 20, 24, 30))
            setPadding(48, 48, 48, 48)
            visibility = android.view.View.GONE
        }
        resultText = TextView(this).apply { setTextColor(Color.WHITE); textSize = 20f }
        results.addView(resultText)
        fun button(label: String, onClick: () -> Unit) = Button(this).apply { text = label; setOnClickListener { onClick() } }
        results.addView(button("Share the head (STL)") { share(store.stl, "model/stl") })
        results.addView(button("Share the whole scan (zip)") { share(store.zip(), "application/zip") })
        results.addView(button("Scan again") { recreate() })
        results.addView(button("Done") { finish() })
        val zoomBar = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER }
        for (z in listOf(1f, 1.5f, 2f)) zoomBar.addView(button("${if (z == 1f) "1" else z}x") {
            camera?.cameraControl?.setZoomRatio(z)
            prefs.edit().putFloat("zoom", z).apply()
        })
        setContentView(FrameLayout(this).apply {
            addView(preview)
            addView(ring)
            addView(zoomBar, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP))
            addView(results, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER))
        })
        ring.status = "Looking for the collar…"
        if (ContextCompat.checkSelfPermission(this, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) startCamera()
        else askCamera.launch(Manifest.permission.CAMERA)
    }

    override fun onDestroy() {
        super.onDestroy()
        worker.shutdown()
        cues.close()
        segmenter.close()
    }

    @OptIn(ExperimentalCamera2Interop::class)
    private fun startCamera() {
        val future = ProcessCameraProvider.getInstance(this)
        future.addListener({
            val provider = future.get()
            val pv = Preview.Builder().build().also { it.surfaceProvider = preview.surfaceProvider }
            val selector = ResolutionSelector.Builder()
                .setAspectRatioStrategy(AspectRatioStrategy.RATIO_4_3_FALLBACK_AUTO_STRATEGY)
                .setResolutionStrategy(ResolutionStrategy(Size(1920, 1440), ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER))
                .build()
            val analysis = ImageAnalysis.Builder()
                .setResolutionSelector(selector)
                .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                .setOutputImageFormat(ImageAnalysis.OUTPUT_IMAGE_FORMAT_RGBA_8888)
                .build()
            analysis.setAnalyzer(worker) { analyze(it) }
            provider.unbindAll()
            val cam = provider.bindToLifecycle(this, CameraSelector.DEFAULT_BACK_CAMERA, pv, analysis)
            camera = cam
            val id = Camera2CameraInfo.from(cam.cameraInfo).cameraId
            chars = (getSystemService(Context.CAMERA_SERVICE) as CameraManager).getCameraCharacteristics(id)
            cam.cameraControl.setZoomRatio(getSharedPreferences("headfit", Context.MODE_PRIVATE).getFloat("zoom", 1.5f))
        }, ContextCompat.getMainExecutor(this))
    }

    private fun now() = (SystemClock.elapsedRealtime() - t0) / 1000.0

    private fun analyze(image: ImageProxy) {
        val ch = chars
        if (ch == null || state == State.CARVING || state == State.DONE) { image.close(); return }
        val rot = image.imageInfo.rotationDegrees
        val zoom = camera?.cameraInfo?.zoomState?.value?.zoomRatio ?: 1f
        val k = Intrinsics.of(ch, image.width, image.height, zoom, rot)
        val raw = image.toBitmap()
        image.close()
        val frame = if (rot == 0) raw else Bitmap.createBitmap(raw, 0, 0, raw.width, raw.height, Matrix().apply { postRotate(rot.toFloat()) }, true)
        val rgba = Mat()
        Utils.bitmapToMat(frame, rgba)
        val gray = Mat()
        Imgproc.cvtColor(rgba, gray, Imgproc.COLOR_RGBA2GRAY)
        val res = tracker.track(gray, k)
        val t = now()
        val pose = res.pose
        val box = pose?.let { headBox(it, k) }
        val inFrame = box != null && box.left >= -0.02f * frame.width && box.top >= -0.02f * frame.height &&
            box.right <= 1.02f * frame.width && box.bottom <= 1.02f * frame.height

        when (state) {
            State.LOOKING -> {
                if (pose != null && res.reprojectionPx < 3.0 && inFrame) {
                    if (stableSince < 0) stableSince = t
                    if (t - stableSince > 1.5) main.post { countdown() }
                } else {
                    stableSince = -1.0
                    if (pose != null && !inFrame && t - lastFramingTip > 8) {
                        lastFramingTip = t
                        cues.say(if (box != null && box.top < 0) "The top of your head is cut off. Move the camera back or tilt it up." else "Move the camera back a little, so all of your head is in the picture.")
                    }
                }
            }
            State.SCANNING -> scanFrame(res, pose, box, inFrame, frame, gray, k, t)
            else -> {}
        }
        main.post {
            ring.frameW = frame.width; ring.frameH = frame.height
            ring.markers = res.centres
            ring.headBox = box
            ring.filled = coverage.filled
            ring.angle = pose?.viewAngleDeg() ?: Double.NaN
            if (state == State.LOOKING || state == State.SCANNING) {
                ring.status = if (pose == null) "Collar: ${res.markers} marker(s) seen, need 2" else
                    "Collar: ${res.markers} markers · %.2f m · %.0f°/s · %d/36".format(pose.distance(), coverage.rateDegPerSec, coverage.count)
            }
            ring.invalidate()
        }
    }

    /** Where the head will be in the picture: the box above the collar that gets carved. */
    private fun headBox(pose: Pose, k: DoubleArray): RectF? {
        var x0 = Float.MAX_VALUE; var y0 = Float.MAX_VALUE; var x1 = -Float.MAX_VALUE; var y1 = -Float.MAX_VALUE
        for (x in listOf(-0.15, 0.15)) for (y in listOf(-0.15, 0.15)) for (z in listOf(0.0, 0.36)) {
            val p = pose.project(doubleArrayOf(x, y, z), k) ?: return null
            x0 = minOf(x0, p[0].toFloat()); x1 = maxOf(x1, p[0].toFloat())
            y0 = minOf(y0, p[1].toFloat()); y1 = maxOf(y1, p[1].toFloat())
        }
        return RectF(x0, y0, x1, y1)
    }

    private fun countdown() {
        if (state != State.LOOKING) return
        state = State.COUNTDOWN
        cues.say("I can see the collar. When I say go, turn slowly to your left, all the way round.", flush = true)
        val steps = listOf(5500L to { cues.tick() }, 6500L to { cues.tick() }, 7500L to { cues.tick() },
            8500L to { cues.say("Go."); startScan() })
        for ((at, f) in steps) main.postDelayed({ f() }, at)
    }

    private fun startScan() {
        coverage = Coverage()
        state = State.SCANNING
    }

    private fun scanFrame(res: CollarTracker.Result, pose: Pose?, box: RectF?, inFrame: Boolean, frame: Bitmap, gray: Mat, k: DoubleArray, t: Double) {
        if (pose == null) {
            if (lostSince < 0) lostSince = t
            if (t - lostSince > 2.5 && t - lastLostWarning > 6) {
                lastLostWarning = t
                cues.warn(); cues.say("I can't see the collar.")
            }
            return
        }
        lostSince = -1.0
        val angle = pose.viewAngleDeg()
        var usable = res.markers >= 2 && res.reprojectionPx < 2.5 && inFrame && pose.distance() in 0.4..3.0
        val crop = box?.let { clampRect(it, frame.width, frame.height) }
        if (usable && crop != null) usable = sharpEnough(gray, crop)
        for (e in coverage.offer(angle, t, usable && crop != null)) when (e) {
            is Coverage.Event.Filled -> {
                capture(e.slot, angle, frame, crop!!, k, pose)
                if ((e.count * 4) % coverage.slots != 0 || e.count == coverage.slots) cues.chirp()
            }
            is Coverage.Event.Quarter -> cues.quarter()
            Coverage.Event.TooFast -> { cues.warn(); cues.say("Slower.") }
            is Coverage.Event.Missing -> cues.say("Keep turning. I still need ${coverage.sideName(e.slots.first())}.")
            Coverage.Event.Complete -> main.post { finishScan() }
        }
    }

    private fun clampRect(b: RectF, w: Int, h: Int): Rect {
        val x0 = b.left.roundToInt().coerceIn(0, w - 2); val y0 = b.top.roundToInt().coerceIn(0, h - 2)
        val x1 = b.right.roundToInt().coerceIn(x0 + 1, w); val y1 = b.bottom.roundToInt().coerceIn(y0 + 1, h)
        return Rect(x0, y0, x1 - x0, y1 - y0)
    }

    /** Not blurred by the turning: Laplacian variance over the head, against this scan's own frames. */
    private fun sharpEnough(gray: Mat, crop: Rect): Boolean {
        val roi = Mat(gray, crop)
        val small = Mat()
        Imgproc.resize(roi, small, org.opencv.core.Size(), 0.5, 0.5, Imgproc.INTER_AREA)
        val lap = Mat()
        Imgproc.Laplacian(small, lap, org.opencv.core.CvType.CV_64F)
        val mean = MatOfDouble(); val dev = MatOfDouble()
        Core.meanStdDev(lap, mean, dev)
        val v = dev.get(0, 0)[0].let { it * it }
        sharpness.addLast(v)
        if (sharpness.size > 40) sharpness.removeFirst()
        val median = sharpness.sorted()[sharpness.size / 2]
        return v >= maxOf(8.0, 0.55 * median)
    }

    private fun capture(slot: Int, angle: Double, frame: Bitmap, crop: Rect, k: DoubleArray, pose: Pose) {
        val part = Bitmap.createBitmap(frame, crop.x, crop.y, crop.width, crop.height)
        val f = minOf(1.0, 512.0 / maxOf(crop.width, crop.height))
        val pic = if (f < 1) Bitmap.createScaledBitmap(part, (crop.width * f).roundToInt(), (crop.height * f).roundToInt(), true) else part
        val sx = pic.width.toDouble() / crop.width; val sy = pic.height.toDouble() / crop.height
        val kc = doubleArrayOf(k[0] * sx, k[1] * sy, (k[2] - crop.x) * sx, (k[3] - crop.y) * sy)
        val mask = segmenter.mask(pic)
        synchronized(views) { views += View(mask, pic.width, pic.height, kc, pose) }
        store.addView(slot, angle, pic, mask, kc, pose)
    }

    private fun finishScan() {
        if (state != State.SCANNING) return
        state = State.CARVING
        cues.done()
        cues.say("Scan complete. You can stop turning.")
        ring.big = "Making the head…"
        ring.invalidate()
        Thread {
            val snapshot = synchronized(views) { ArrayList(views) }
            val mesh = Carver.carve(snapshot) { p -> main.post { ring.big = "Making the head ${(p * 100).toInt()}%"; ring.invalidate() } }
            val size = Carver.measure(mesh)
            store.saveResult(mesh, size)
            main.post { showResult(size, mesh) }
        }.start()
    }

    private fun showResult(size: HeadSize, mesh: HeadMesh) {
        state = State.DONE
        ring.big = ""
        ring.invalidate()
        val cm = size.circumference / 10
        cues.say("Your head measures %.1f centimetres round. It's a %s.".format(cm, size.form))
        resultText.text = "Head circumference: %.1f cm\nLength: %.0f mm   Breadth: %.0f mm\nShape: %s (%.2f)\n\n%,d triangles, saved in %s"
            .format(cm, size.length, size.breadth, size.form, size.ratio, mesh.triangleCount, store.dir.name)
        results.visibility = android.view.View.VISIBLE
    }

    private fun share(file: java.io.File, type: String) {
        if (!file.exists()) return
        val uri = FileProvider.getUriForFile(this, "$packageName.files", file)
        startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).apply {
            this.type = type
            putExtra(Intent.EXTRA_STREAM, uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }, "Share ${file.name}"))
    }
}
