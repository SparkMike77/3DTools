import java.net.URI

plugins {
    id("com.android.application")
}

android {
    namespace = "app.tools3d.headfit"
    compileSdk = 36

    defaultConfig {
        // Placeholder id: pick the real one before the first Play Store upload (it can't change after).
        applicationId = "app.tools3d.headfit"
        minSdk = 29
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
        ndk { abiFilters += listOf("arm64-v8a") }   // Pixel 6 and nearly every current phone
    }

    buildTypes {
        release {
            isMinifyEnabled = false
        }
    }

    androidResources { noCompress += "tflite" }

    testOptions { unitTests.isReturnDefaultValues = true }
}

dependencies {
    implementation("androidx.activity:activity-ktx:1.9.3")
    implementation("androidx.camera:camera-core:1.4.2")
    implementation("androidx.camera:camera-camera2:1.4.2")
    implementation("androidx.camera:camera-lifecycle:1.4.2")
    implementation("androidx.camera:camera-view:1.4.2")
    implementation("org.opencv:opencv:4.14.0")                     // ArUco markers, pose (Apache 2.0)
    implementation("com.google.mediapipe:tasks-vision:1.2.3")    // person segmentation (Apache 2.0)
    testImplementation("junit:junit:4.13.2")
}

// MediaPipe's multi-class selfie segmenter (Apache 2.0): fetched once, not kept in git.
val segmenterModel = layout.projectDirectory.file("src/main/assets/selfie_multiclass_256x256.tflite")
val fetchModels = tasks.register("fetchModels") {
    outputs.file(segmenterModel)
    doLast {
        val f = segmenterModel.asFile
        if (!f.exists()) {
            f.parentFile.mkdirs()
            URI("https://storage.googleapis.com/mediapipe-models/image_segmenter/selfie_multiclass_256x256/float32/latest/selfie_multiclass_256x256.tflite")
                .toURL().openStream().use { input -> f.outputStream().use { input.copyTo(it) } }
        }
    }
}
tasks.named("preBuild") { dependsOn(fetchModels) }
