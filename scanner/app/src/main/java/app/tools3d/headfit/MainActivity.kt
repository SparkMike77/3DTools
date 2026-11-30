package app.tools3d.headfit

import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.os.Bundle
import android.text.InputType
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.core.content.FileProvider
import org.opencv.android.OpenCVLoader
import java.io.File

/** Home: print the collar, set the neck size read off it, start a scan, and past scans. */
class MainActivity : ComponentActivity() {
    private lateinit var list: LinearLayout

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        OpenCVLoader.initLocal()
        val prefs = getSharedPreferences("headfit", Context.MODE_PRIVATE)
        val col = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setPadding(48, 64, 48, 48) }
        fun text(s: String, size: Float = 16f) = TextView(this).apply { text = s; textSize = size; setPadding(0, 12, 0, 12) }
        fun button(label: String, onClick: () -> Unit) = Button(this).apply { text = label; setOnClickListener { onClick() } }
        col.addView(text("HeadFit", 28f))
        col.addView(text(
            "1. Print the collar (actual size), cut out the three pieces and tape them into one strip.\n" +
            "2. Put on a swim cap or tight beanie, and the collar: print side out, start at your throat, wrapped to your left.\n" +
            "3. Read the ruler where the end overlaps the start, and enter it below.\n" +
            "4. Phone on a tripod in portrait, about 1 m away, at forehead height. Turn the media volume up.\n" +
            "5. Sit on a swivel chair facing it and press Start. When it says go, turn slowly to your left. " +
            "Each chirp is another view; a buzz means slow down. It tells you when it's done."))
        col.addView(button("Print the collar (PDF)") { printCollar() })
        col.addView(text("Neck size on the collar ruler (cm):"))
        val neck = EditText(this).apply {
            inputType = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL
            setText("%.1f".format(prefs.getFloat("neck_mm", 380f) / 10))
        }
        col.addView(neck)
        col.addView(button("Start a head scan") {
            val cm = neck.text.toString().toFloatOrNull()
            if (cm == null || cm < 25 || cm > Collar.LENGTH_MM / 10) {
                neck.error = "Between 25 and ${(Collar.LENGTH_MM / 10).toInt()} cm"
                return@button
            }
            prefs.edit().putFloat("neck_mm", cm * 10).apply()
            startActivity(Intent(this, ScanActivity::class.java))
        })
        col.addView(text("Scans", 20f))
        list = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        col.addView(list)
        setContentView(ScrollView(this).apply { setBackgroundColor(Color.WHITE); addView(col) })
    }

    override fun onResume() {
        super.onResume()
        list.removeAllViews()
        for (s in ScanStore.all(this).take(20)) {
            val row = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setPadding(0, 8, 0, 8) }
            row.addView(TextView(this).apply { text = s.summary() })
            if (s.stl.exists()) row.addView(Button(this).apply { text = "Share STL"; setOnClickListener { share(s.stl, "model/stl") } })
            row.addView(Button(this).apply { text = "Share whole scan"; setOnClickListener { share(s.zip(), "application/zip") } })
            list.addView(row)
        }
    }

    private fun printCollar() {
        val f = File(cacheDir, "headfit-collar.pdf")
        CollarPdf.write(f)
        val uri = FileProvider.getUriForFile(this, "$packageName.files", f)
        startActivity(Intent.createChooser(Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, "application/pdf")
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }, "Open the collar to print it"))
    }

    private fun share(file: File, type: String) {
        val uri = FileProvider.getUriForFile(this, "$packageName.files", file)
        startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).apply {
            this.type = type
            putExtra(Intent.EXTRA_STREAM, uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }, "Share ${file.name}"))
    }
}
