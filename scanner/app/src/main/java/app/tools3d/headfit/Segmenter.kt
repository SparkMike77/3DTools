package app.tools3d.headfit

import android.content.Context
import android.graphics.Bitmap
import com.google.mediapipe.framework.image.BitmapImageBuilder
import com.google.mediapipe.framework.image.ByteBufferExtractor
import com.google.mediapipe.tasks.core.BaseOptions
import com.google.mediapipe.tasks.vision.core.RunningMode
import com.google.mediapipe.tasks.vision.imagesegmenter.ImageSegmenter

/**
 * The person's outline in a picture: MediaPipe's multi-class selfie segmenter (background, hair,
 * body skin, face skin, clothes, accessories); everything but background counts, so a swim cap
 * (hair or accessory) is part of the head.
 */
class Segmenter(context: Context) : AutoCloseable {
    private val segmenter = ImageSegmenter.createFromOptions(
        context,
        ImageSegmenter.ImageSegmenterOptions.builder()
            .setBaseOptions(BaseOptions.builder().setModelAssetPath("selfie_multiclass_256x256.tflite").build())
            .setRunningMode(RunningMode.IMAGE)
            .setOutputCategoryMask(true)
            .setOutputConfidenceMasks(false)
            .build(),
    )

    /** Row-major mask of `bitmap`'s size: 1 = person, 0 = background. */
    fun mask(bitmap: Bitmap): ByteArray {
        val result = segmenter.segment(BitmapImageBuilder(bitmap).build())
        val img = result.categoryMask().get()
        val buf = ByteBufferExtractor.extract(img)
        val w = img.width; val h = img.height
        val out = ByteArray(bitmap.width * bitmap.height)
        // The mask may come back at the model's size: sample it at the picture's.
        for (y in 0 until bitmap.height) {
            val my = y * h / bitmap.height
            for (x in 0 until bitmap.width) {
                val mx = x * w / bitmap.width
                out[y * bitmap.width + x] = if (buf.get(my * w + mx).toInt() != 0) 1 else 0
            }
        }
        return out
    }

    override fun close() = segmenter.close()
}
