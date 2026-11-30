package app.tools3d.headfit

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.pdf.PdfDocument
import org.opencv.android.Utils
import org.opencv.core.Mat
import org.opencv.objdetect.Objdetect
import java.io.File

/**
 * The printable collar: the strip in three pieces on one Letter page, to cut out and tape end to
 * end (back side), with a centimetre ruler along the bottom edge for reading the neck size, and a
 * 100 mm bar to check the printer printed at actual size.
 */
object CollarPdf {
    private const val PT = 72.0 / 25.4   // points per mm
    private const val PIECES = 3

    fun write(file: File) {
        val doc = PdfDocument()
        val page = doc.startPage(PdfDocument.PageInfo.Builder(612, 792, 1).create())
        draw(page.canvas)
        doc.finishPage(page)
        file.outputStream().use { doc.writeTo(it) }
        doc.close()
    }

    private fun mm(v: Double) = (v * PT).toFloat()

    private fun draw(c: Canvas) {
        val text = Paint().apply { color = Color.BLACK; textSize = mm(3.2); isAntiAlias = true }
        val small = Paint(text).apply { textSize = mm(2.2) }
        val bold = Paint(text).apply { typeface = Typeface.DEFAULT_BOLD; textSize = mm(4.5) }
        val line = Paint().apply { color = Color.GRAY; style = Paint.Style.STROKE; strokeWidth = 0.5f }
        val ink = Paint().apply { color = Color.BLACK; strokeWidth = mm(0.25) }
        val x0 = 20.0
        var y = 16.0
        c.drawText("HeadFit collar", mm(x0), mm(y), bold); y += 7
        for (s in listOf(
            "Print at ACTUAL SIZE (100%, no \"fit to page\"). Check: the bar below must measure 100 mm.",
            "Cut out the three pieces along the grey lines and tape them end to end on the back, 1-2-3, ruler edge down.",
            "Wear it print side out, ruler at the bottom: start of piece 1 at your throat, wrap round to your left.",
            "Where the end overlaps the start, read the ruler at the start line: that is your neck size for the app.",
        )) { c.drawText(s, mm(x0), mm(y), text); y += 5 }
        y += 2
        c.drawLine(mm(x0), mm(y), mm(x0 + 100), mm(y), ink)
        for (i in 0..10) c.drawLine(mm(x0 + i * 10), mm(y - 1.5), mm(x0 + i * 10), mm(y + 1.5), ink)
        c.drawText("100 mm", mm(x0 + 103), mm(y + 1.2), text)
        y += 10

        val perPiece = Collar.COUNT / PIECES
        val pieceW = perPiece * Collar.PITCH_MM
        val dict = Objdetect.getPredefinedDictionary(Objdetect.DICT_4X4_50)
        val crisp = Paint().apply { isFilterBitmap = false; isAntiAlias = false }
        for (p in 0 until PIECES) {
            val top = y
            c.drawRect(RectF(mm(x0), mm(top), mm(x0 + pieceW), mm(top + Collar.STRIP_MM)), line)
            for (i in 0 until perPiece) {
                val id = p * perPiece + i
                val m = Mat()
                Objdetect.generateImageMarker(dict, id, 120, m, 1)
                val bmp = Bitmap.createBitmap(120, 120, Bitmap.Config.ARGB_8888)
                Utils.matToBitmap(m, bmp)
                val left = x0 + i * Collar.PITCH_MM + (Collar.PITCH_MM - Collar.MARKER_MM) / 2
                val mt = top + Collar.MARKER_ABOVE_MM
                c.drawBitmap(bmp, null, RectF(mm(left), mm(mt), mm(left + Collar.MARKER_MM), mm(mt + Collar.MARKER_MM)), crisp)
            }
            // Ruler: mm from the start of the whole strip, numbered every cm, along the bottom.
            val bottom = top + Collar.STRIP_MM
            val startMm = p * pieceW
            var s = Math.ceil(startMm).toInt()
            while (s <= startMm + pieceW) {
                val x = x0 + (s - startMm)
                val len = if (s % 10 == 0) 3.0 else if (s % 5 == 0) 2.0 else 1.0
                c.drawLine(mm(x), mm(bottom - len), mm(x), mm(bottom), ink)
                if (s % 10 == 0 && s > 0) c.drawText("${s / 10}", mm(x - 1.2), mm(bottom - 3.6), small)
                s++
            }
            c.drawText("${p + 1}", mm(x0 + pieceW + 3), mm(top + Collar.STRIP_MM / 2 + 1.5), bold)
            if (p == 0) c.drawText("start: throat", mm(x0 + 0.8), mm(top + 3.0), small)
            y += Collar.STRIP_MM + 8
        }
        c.drawText("Markers are ArUco 4x4 ids 0-${Collar.COUNT - 1}, ${Collar.MARKER_MM.toInt()} mm, every ${Collar.PITCH_MM.toInt()} mm.", mm(x0), mm(y), small)
    }
}
