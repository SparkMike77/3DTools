package app.tools3d.headfit

import android.content.Context
import android.graphics.Bitmap
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream

/**
 * A scan on disk: each view's picture (JPEG), outline (PNG) and pose, the session settings, and
 * once carved the head (STL) and its measurements. Kept so a scan can be carved again with better
 * settings, or sent off whole for checking.
 */
class ScanStore(val dir: File) {
    companion object {
        fun root(context: Context) = File(context.getExternalFilesDir(null), "scans").apply { mkdirs() }

        fun create(context: Context): ScanStore {
            val name = SimpleDateFormat("yyyyMMdd-HHmmss", Locale.US).format(Date())
            return ScanStore(File(root(context), name).apply { mkdirs() })
        }

        fun all(context: Context): List<ScanStore> =
            root(context).listFiles { f -> f.isDirectory }?.sortedByDescending { it.name }?.map { ScanStore(it) } ?: emptyList()
    }

    private val views = JSONArray()
    var circumferenceMm = 0.0

    val stl get() = File(dir, "head.stl")
    val measurements get() = File(dir, "measurements.json")

    fun addView(slot: Int, angle: Double, picture: Bitmap, mask: ByteArray, k: DoubleArray, pose: Pose) {
        val name = "view_%02d".format(slot)
        File(dir, "$name.jpg").outputStream().use { picture.compress(Bitmap.CompressFormat.JPEG, 90, it) }
        val m = Bitmap.createBitmap(picture.width, picture.height, Bitmap.Config.ALPHA_8)
        val px = ByteArray(mask.size) { if (mask[it].toInt() != 0) 255.toByte() else 0 }
        m.copyPixelsFromBuffer(java.nio.ByteBuffer.wrap(px))
        File(dir, "${name}_mask.png").outputStream().use { m.compress(Bitmap.CompressFormat.PNG, 100, it) }
        views.put(JSONObject().apply {
            put("slot", slot); put("angle", angle); put("picture", "$name.jpg"); put("mask", "${name}_mask.png")
            put("w", picture.width); put("h", picture.height)
            put("k", JSONArray(k.toList())); put("r", JSONArray(pose.r.toList())); put("t", JSONArray(pose.t.toList()))
        })
        saveSession()
    }

    fun saveSession() {
        File(dir, "session.json").writeText(JSONObject().apply {
            put("collar", JSONObject().apply {
                put("circumference_mm", circumferenceMm); put("count", Collar.COUNT)
                put("marker_mm", Collar.MARKER_MM); put("pitch_mm", Collar.PITCH_MM)
            })
            put("views", views)
        }.toString(1))
    }

    fun saveResult(mesh: HeadMesh, size: HeadSize) {
        stl.outputStream().buffered().use { mesh.writeStl(it) }
        measurements.writeText(JSONObject().apply {
            put("circumference_mm", size.circumference); put("length_mm", size.length); put("breadth_mm", size.breadth)
            put("ratio", size.ratio); put("form", size.form); put("measured_at_mm", size.atHeight); put("height_mm", size.height)
        }.toString(1))
    }

    fun summary(): String {
        if (!measurements.exists()) return "${dir.name}: not carved"
        val m = JSONObject(measurements.readText())
        return "%s: %.1f cm round, %.0f x %.0f mm, %s".format(dir.name, m.getDouble("circumference_mm") / 10,
            m.getDouble("length_mm"), m.getDouble("breadth_mm"), m.getString("form"))
    }

    /** The whole scan in one file, for sending off. */
    fun zip(): File {
        val out = File(dir.parentFile, "${dir.name}.zip")
        ZipOutputStream(out.outputStream().buffered()).use { z ->
            for (f in dir.listFiles().orEmpty().sortedBy { it.name }) {
                z.putNextEntry(ZipEntry("${dir.name}/${f.name}"))
                f.inputStream().use { it.copyTo(z) }
                z.closeEntry()
            }
        }
        return out
    }
}
