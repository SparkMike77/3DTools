package app.tools3d.headfit

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.speech.tts.TextToSpeech
import java.util.Locale
import kotlin.math.PI
import kotlin.math.min
import kotlin.math.sin

/**
 * What the person being scanned hears, since they can't see the screen: short synthesised sounds
 * for progress, and a voice for anything that needs words.
 */
class Cues(context: Context) {
    private val rate = 44100
    private val attrs = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_MEDIA)
        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
        .build()
    @Volatile private var ttsReady = false
    private lateinit var tts: TextToSpeech

    init {
        tts = TextToSpeech(context) { status ->
            if (status == TextToSpeech.SUCCESS) {
                tts.language = Locale.getDefault()
                ttsReady = true
            }
        }
    }

    private val chirpPcm = sweep(1500.0, 2600.0, 0.07)
    private val quarterPcm = sweep(1800.0, 3000.0, 0.07) + silence(0.06) + sweep(1800.0, 3000.0, 0.07)
    private val warnPcm = tone(330.0, 0.25, square = true)
    private val tickPcm = tone(1000.0, 0.12)
    private val donePcm = tone(1047.0, 0.12) + tone(1319.0, 0.12) + tone(1568.0, 0.25)

    /** A slot got its view. */
    fun chirp() = play(chirpPcm)
    /** A quarter of the way round. */
    fun quarter() = play(quarterPcm)
    /** Too fast, or lost the collar. */
    fun warn() = play(warnPcm)
    /** Countdown tick. */
    fun tick() = play(tickPcm)
    fun done() = play(donePcm)

    fun say(text: String, flush: Boolean = false) {
        if (!ttsReady) return
        tts.speak(text, if (flush) TextToSpeech.QUEUE_FLUSH else TextToSpeech.QUEUE_ADD, null, text.hashCode().toString())
    }

    fun close() {
        tts.stop(); tts.shutdown()
    }

    private fun play(pcm: ShortArray) {
        val track = AudioTrack.Builder()
            .setAudioAttributes(attrs)
            .setAudioFormat(AudioFormat.Builder().setSampleRate(rate).setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                .setChannelMask(AudioFormat.CHANNEL_OUT_MONO).build())
            .setTransferMode(AudioTrack.MODE_STATIC)
            .setBufferSizeInBytes(pcm.size * 2)
            .build()
        track.write(pcm, 0, pcm.size)
        track.setNotificationMarkerPosition(pcm.size)
        track.setPlaybackPositionUpdateListener(object : AudioTrack.OnPlaybackPositionUpdateListener {
            override fun onMarkerReached(t: AudioTrack) { t.release() }
            override fun onPeriodicNotification(t: AudioTrack) {}
        })
        track.play()
    }

    private fun envelope(i: Int, n: Int): Double {
        val edge = min(n / 6, (0.008 * rate).toInt()).coerceAtLeast(1)
        return min(1.0, min(i, n - 1 - i).toDouble() / edge)
    }

    private fun sweep(f0: Double, f1: Double, sec: Double): ShortArray {
        val n = (sec * rate).toInt()
        var phase = 0.0
        return ShortArray(n) { i ->
            val f = f0 + (f1 - f0) * i / n
            phase += 2 * PI * f / rate
            (sin(phase) * envelope(i, n) * 0.8 * Short.MAX_VALUE).toInt().toShort()
        }
    }

    private fun tone(f: Double, sec: Double, square: Boolean = false): ShortArray {
        val n = (sec * rate).toInt()
        return ShortArray(n) { i ->
            var s = sin(2 * PI * f * i / rate)
            if (square) s = s.coerceIn(-0.4, 0.4) / 0.4 * 0.7
            (s * envelope(i, n) * 0.8 * Short.MAX_VALUE).toInt().toShort()
        }
    }

    private fun silence(sec: Double) = ShortArray((sec * rate).toInt())
}
