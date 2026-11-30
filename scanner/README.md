# HeadFit (Android)

Scans a head for fitting helmets and head-mounted gear, alone, with one phone: the phone stands on
a tripod, you turn on a swivel chair, and the app carves your head from its outline seen all the
way round (shape from silhouettes). Output: an STL in mm (Z up, face towards -Y) for 3DTools or
any slicer, plus circumference, length, breadth and head form (long / intermediate / round oval).

## How a scan works

1. **Collar.** "Print the collar" makes a PDF: 18 ArUco markers (4x4, 20 mm, every 26 mm) in three
   pieces, with a centimetre ruler along the bottom and a 100 mm check bar. Print at actual size,
   tape the pieces end to end, wear it print side out from the throat round to the left, and enter
   the ruler reading where the end overlaps the start (the neck size). The markers give the
   camera's exact position relative to your neck in every frame, with true scale.
2. **Set up.** Swim cap or tight beanie (hair adds centimetres). Phone in portrait about 1 m away
   at forehead height, media volume up.
3. **Scan.** Press Start and sit down. When the app sees the collar it says so, counts down three
   ticks and says "go": turn slowly to your left. Each 10° slot that gets a sharp view chirps
   (36 in all), each quarter chirps twice, a low buzz plus "slower" means too fast, and after a
   full turn it names any side still missing. "Scan complete" when all 36 are in.
4. **Head.** Carved on the phone in a few seconds: a 2.5 mm voxel grid kept where every outline
   (MediaPipe person segmentation of the head crop) agrees, smoothed (surface nets + Taubin), cut
   flat just above the collar. Then the measurements are spoken and shown, with Share buttons.

Each scan keeps its views (picture, outline, pose) in the app's files, so it can be re-carved or
shared whole ("Share whole scan").

## Code (`app/src/main/java/app/tools3d/headfit/`)

- `Collar.kt`: collar geometry (marker corners on the neck cylinder) and `Pose`.
- `CollarTracker.kt`: ArUco detection and one PnP solve over every visible corner; camera
  intrinsics from Camera2 calibration data.
- `Coverage.kt`: the 36 slots, turn rate, and the events the sounds follow.
- `Cues.kt`: synthesised chirps / buzz and text-to-speech.
- `Segmenter.kt`: MediaPipe selfie multi-class segmenter (the model is downloaded at build time).
- `Carver.kt`: carving, surface nets, smoothing, STL, measurements.
- `ScanActivity.kt`, `MainActivity.kt`, `RingView.kt`, `CollarPdf.kt`, `ScanStore.kt`: the app.

`Collar`, `Coverage` and `Carver` are plain Kotlin and unit-tested on the desktop (a synthetic
ellipsoid head seen from 36 cameras carves to within 6% volume and 8 mm circumference).

## Build

```
cd scanner
./gradlew testDebugUnitTest      # desktop tests
./gradlew assembleDebug          # app/build/outputs/apk/debug/app-debug.apk
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

Uses the Android SDK in `local.properties`. Libraries: CameraX, OpenCV 4.10 (ArUco, pose),
MediaPipe Tasks Vision (segmentation), all Apache 2.0.

## Later

- Face detail with the front camera (sweep the phone across the face; MediaPipe face landmarks
  fused onto the scan), possibly a paid extra.
- The application id `app.tools3d.headfit` is a placeholder: choose the final one before the
  first Play Store upload.
