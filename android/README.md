# Ashina for Android

Ashina is an offline PDF reader and editor for Android 9 or later. This first build targets ARM64 phones and tablets. Kotlin provides the Android UI, file picker, and share sheet. The shared Rust engine reads, renders, searches, and writes PDFs.

## Using the app

- **Open PDFs** lets you select one or more PDFs in Android Files. Tap a tab to switch documents and use its close icon to close it. **New blank PDF** starts an A4 document. You can also open a PDF from another Android app.
- **Read** supports pinch zoom, double-tap zoom, page swipes at fit, page buttons, and jumping to a page. **Find** searches the PDF text layer.
- **Annotate** creates text highlights and sticky notes. Drag across text to highlight it, or tap the page to place a note. Tap an Ashina note to read it.
- **Draw** supports finger or stylus input. Tap **Finger on** to switch to pen-only. **Sign** places a handwritten ink signature. Tap **Done** to commit the strokes.
- **Forms** fills standard AcroForm text, date, check box, radio, and single-choice fields.
- **Pages** moves, rotates, inserts, or appends pages. **Page tools** in the document menu also opens these actions.
- Tap the **Share** icon to send the active PDF through the Android share sheet. Apps that accept PDF attachments, such as WhatsApp, appear when available. **Document → Print PDF** opens the Android print panel with your printers and Save as PDF. The Document menu also saves a separate PDF copy and undoes recent PDF edits. Ashina keeps open tabs, their working copies, and each reading position on-device between launches. The source PDF stays intact.

This build excludes OCR, certificate signing, and direct editing of existing PDF text. Signed PDFs open read-only. XFA forms and password entry are outside this build. Note creation uses standard PDF annotations, with the note reader currently showing notes saved by Ashina. The 128 MiB limit applies to the input and the edited result.

## Build and sign

The build uses JDK 21, Gradle 9.8.2, Android SDK platform 36 and build-tools 36.0.0, NDK r30, and Rust with the `aarch64-linux-android` target. Set `ANDROID_HOME` and, if the NDK is outside that SDK, `ANDROID_NDK_HOME`. From the repository root:

```sh
rustup target add aarch64-linux-android
gradle -p android assembleRelease
sh android/package-apk.sh
```

The signing script uses a dedicated local test key in the ignored `android/.signing/` directory. For another signing identity, set `ASHINA_ANDROID_KEYSTORE`, `ASHINA_ANDROID_KEYSTORE_PASSWORD_FILE`, and `ASHINA_ANDROID_KEY_ALIAS`. Store the private keystore and its password securely. Updates to this local APK need the same signing identity.

## Verify the PDF round trip

Run `cargo test --locked --manifest-path android/core/Cargo.toml` for the desktop-to-Android engine round trip. To include the UI and JNI smoke test, first generate the synthetic fixture, then run on a fresh ARM64 emulator:

```sh
mkdir -p android/app/build/generated/smokeAssets
ASHINA_ANDROID_TEST_FIXTURE="$PWD/android/app/build/generated/smokeAssets/form.pdf" \
  cargo test --locked --manifest-path android/core/Cargo.toml
gradle -p android assembleRelease assembleReleaseAndroidTest
sh android/package-apk.sh
adb install -r artifacts/android-1.1.1/Ashina-Android-1.1.1-arm64.apk

# Sign the instrumentation APK with the same key as Ashina.
"$ANDROID_HOME/build-tools/36.0.0/apksigner" sign \
  --ks android/.signing/ashina-local.p12 \
  --ks-key-alias ashina-local \
  --ks-pass file:android/.signing/ashina-local.password \
  --out artifacts/android-1.1.1/ashina-smoke.apk \
  android/app/build/outputs/apk/androidTest/release/app-release-androidTest.apk
adb install -r artifacts/android-1.1.1/ashina-smoke.apk
adb shell am instrument -w io.github.gokcol.ashina.test/io.github.gokcol.ashina.AndroidSmoke
```
