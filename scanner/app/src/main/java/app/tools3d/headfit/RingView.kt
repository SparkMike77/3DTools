package app.tools3d.headfit

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.view.View
import kotlin.math.min

/**
 * Drawn over the camera picture: where to put the head, the found markers, and the ring of 36
 * slots round the edge (green once a slot has its view), with a pointer at the current angle.
 */
class RingView(context: Context) : View(context) {
    var filled: BooleanArray = BooleanArray(36)
    var angle = Double.NaN
    var markers: List<DoubleArray> = emptyList()   // in frame pixels
    var frameW = 1; var frameH = 1                 // the frame the markers are in
    var headBox: RectF? = null                     // in frame pixels
    var status = ""
    var big = ""

    private val ringOn = Paint().apply { color = Color.rgb(80, 220, 120); style = Paint.Style.STROKE; strokeWidth = 26f; isAntiAlias = true }
    private val ringOff = Paint(ringOn).apply { color = Color.argb(110, 255, 255, 255) }
    private val pointer = Paint().apply { color = Color.rgb(255, 200, 60); style = Paint.Style.FILL; isAntiAlias = true }
    private val dot = Paint().apply { color = Color.rgb(255, 120, 40); style = Paint.Style.FILL; isAntiAlias = true }
    private val guide = Paint().apply { color = Color.argb(160, 255, 255, 255); style = Paint.Style.STROKE; strokeWidth = 4f; isAntiAlias = true }
    private val text = Paint().apply { color = Color.WHITE; textSize = 40f; isAntiAlias = true; setShadowLayer(4f, 0f, 0f, Color.BLACK) }
    private val bigText = Paint(text).apply { textSize = 72f; textAlign = Paint.Align.CENTER }

    override fun onDraw(c: Canvas) {
        val w = width.toFloat(); val h = height.toFloat()
        // The preview fills the view, cropping the frame to fit (same as PreviewView's FILL_CENTER).
        val scale = maxOf(w / frameW, h / frameH)
        val ox = (w - frameW * scale) / 2; val oy = (h - frameH * scale) / 2
        headBox?.let { b -> c.drawOval(RectF(ox + b.left * scale, oy + b.top * scale, ox + b.right * scale, oy + b.bottom * scale), guide) }
        for (m in markers) c.drawCircle(ox + m[0].toFloat() * scale, oy + m[1].toFloat() * scale, 10f, dot)
        val r = min(w, h) / 2 - 30
        val box = RectF(w / 2 - r, h / 2 - r, w / 2 + r, h / 2 + r)
        val n = filled.size
        for (i in 0 until n) {
            // slot 0 (the face) at the top, going round clockwise as the head turns left
            c.drawArc(box, -90f + i * 360f / n + 1.5f, 360f / n - 3f, false, if (filled[i]) ringOn else ringOff)
        }
        if (!angle.isNaN()) {
            c.save()
            c.rotate(angle.toFloat(), w / 2, h / 2)   // from the top, clockwise like the slots
            c.drawCircle(w / 2, h / 2 - r, 20f, pointer)
            c.restore()
        }
        c.drawText(status, 30f, h - 40f, text)
        if (big.isNotEmpty()) c.drawText(big, w / 2, h * 0.18f, bigText)
    }
}
