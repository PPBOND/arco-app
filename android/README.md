# Android build and validation

Arco Mobile uses the shared Rust app and the Makepad activity. The package is `dev.arco.mobile`,
the minimum Android version is 11 (API 30) and the target is API 33. The pinned Makepad activity
uses API 30 window insets for the keyboard. The manifest asks for Internet access and for the
camera, which only scans the relay invitation or pairing QR code and is optional hardware, disables debugging and
backups and uses Arco's launcher icons. The camera permission is requested when the scan screen
opens. Arco's Rust transport separately checks and confirms private LAN HTTP connections.

The APK carries `arm64-v8a` only, like Moly's. The pinned Makepad does not compile for
`x86_64-linux-android`: `platform/src/os/linux/openxr_sys.rs` assumes `c_char` is `u8`.

## Android input and font patches

Apply `android/ime.patch` after `android/cargo-makepad.patch` in the isolated Makepad
checkout with LF line endings. It changes the activity, InputConnection, JNI bridge and
TextInput together. Build the packager from this checkout. Vendor the patched platform
and widgets crates into the app build **before** producing their Cargo checksums.
The APK must contain matching Java and native input signatures. A packager alone
cannot update the Rust crates resolved by the app.

An editor epoch changes on focus or explicit replacement of focused text. An edit
revision orders Android snapshots within that epoch. A delayed selection or text
echo may only apply to the same revision and outside an active batch. Android
selection offsets use UTF-16. A locked draft releases its editor. Reopening
creates a separate buffer before the IME can publish new edits.

Run the callback-order regression checks with Python 3 and JDK 17 after applying
both patches. These checks use the patched Java methods with in-memory stand-ins
for the Android services and JNI, so device checks are still necessary.

```sh
python3 android/test_ime.py "$WORK/makepad"
```

For device verification, switch between chat, search and a new conversation. Compose
Chinese with suggestions while replies stream, select and replace an emoji, insert
a multiline paste, hide the keyboard with Back and tap again. Confirm that text,
caret and selection survive scrolling and that a new draft never inherits the old
field's composition. Switch directly from Find to the composer and check that
one tap opens it. After Back, cancel a press on Stop and verify the keyboard
stays hidden. Delay a send reply and test both acceptance and refusal. While
the receipt is unresolved, the editor must be inactive. Once it unlocks,
typing must start from exactly the visible text. Use synthetic samples and never log the editable buffer.

### Font atlas uploads

For Android builds, apply `android/atlas-upload.patch` inside the isolated
`makepad-platform` source at the pinned Makepad revision, with LF line endings,
before generating the Cargo vendor manifest. Verify that Cargo resolves this
source for the APK build. The 4096 × 4096 R8 atlas uses a full initial upload
and contiguous scanline updates thereafter. Other textures and platforms keep
the upstream upload path. The distribution includes Makepad's licenses.

## Build

Run the build on the selected NAS (see the local `remote-vm` skill) or, when no NAS is reachable,
on a Windows machine in an isolated directory. Use a path without spaces for the checkout and
tools. Everything below stays inside one work directory: an isolated `RUSTUP_HOME`, the Makepad
checkout and the SDK. Cargo's download cache may be shared.

```sh
# 1. Rust 1.100.1 with the Android target, in an isolated rustup home
export RUSTUP_HOME="$WORK/rustup"
rustup toolchain install 1.100.1 --profile minimal --target aarch64-linux-android

# 2. cargo-makepad from the pinned Makepad revision with Arco's patch
git clone --no-checkout https://github.com/wyeworks/makepad "$WORK/makepad"
git -C "$WORK/makepad" checkout --detach 1aa19396cc42763865deecbe8b5de2b5ddabc67a
git -C "$WORK/makepad" apply --unidiff-zero "$PWD/android/cargo-makepad.patch"
git -C "$WORK/makepad" apply "$PWD/android/ime.patch"
cargo +1.100.1 build --release --manifest-path "$WORK/makepad/tools/cargo_makepad/Cargo.toml" \
  --target-dir "$WORK/packager"
PACKAGER="$WORK/packager/release/cargo-makepad"

# 3. Android 33-ext4, Build Tools 33.0.1, NDK 25.2.9519653 and JDK 17
"$PACKAGER" android --sdk-path="$WORK/sdk" download-sdk
"$PACKAGER" android --sdk-path="$WORK/sdk" expand-sdk
# The expanded JDK lacks lib/ct.sym and bin/keytool; copy both from the JDK archive in
# $WORK/sdk/sources (jdk-17.0.2/lib/ct.sym, jdk-17.0.2/bin/keytool[.exe]).

# 4. The unsigned APK, from the repository root
export MAKEPAD_ANDROID_RUST_TOOLCHAIN=1.100.1
export MAKEPAD=stable
export MAKEPAD_ANDROID_UNSIGNED_MANIFEST="$PWD/android/AndroidManifest.xml"
export MAKEPAD_ANDROID_RES="$PWD/android/res"
export CARGO_BUILD_BUILD_DIR="$PWD/target"
"$PACKAGER" android --sdk-path="$WORK/sdk" --package-name=dev.arco.mobile \
  --app-label=arco_mobile --abi=aarch64 build -p arco-mobile --release --locked
```

On Windows the host toolchain is `1.100.1-x86_64-pc-windows-gnu` with LLVM-MinGW on `PATH`, and
`MAKEPAD_ANDROID_RUST_TOOLCHAIN` names it in full. Put `System32` first on `PATH` there, so
cargo-makepad's `tar` is the Windows one that reads zip files.

Why each setting matters:

| Setting | Reason |
| --- | --- |
| `MAKEPAD=stable` | cargo-makepad otherwise sets `MAKEPAD=lines`, which needs nightly Rust for `proc_macro_span`. The token only adds line information for live design. |
| `CARGO_BUILD_BUILD_DIR` | cargo-makepad finds Makepad's fonts and icons through `<crate>.path` files that build scripts write next to `OUT_DIR`. A Cargo configuration with a separate `build.build-dir` moves them, and the APK then ships without fonts. |
| `MAKEPAD_ANDROID_UNSIGNED_MANIFEST` | Uses this manifest and leaves the APK unsigned. |
| `MAKEPAD_ANDROID_RES` | Overlays Arco's launcher icons on Makepad's resources. |

`cargo-makepad.patch` changes the pinned tool as follows. It applies the settings above, compiles
the activity as Java 8 bytecode for the SDK 33 D8, converts every class javac writes for the
activity to DEX (the upstream list names anonymous classes by number) and looks one directory
deeper for the `.path` files that newer Cargo writes. Android's own Back action no longer runs
before the app sees the key. Back closes a sheet or goes back a screen; with nothing left, the app
moves its task to the back through the activity, like Android does for launcher activities. The
activity gains `arcoPickImage`: the system picker (`ACTION_GET_CONTENT`, no storage permission)
returns one image, which is decoded at most 1568 px long, turned upright by its EXIF orientation
and handed to Rust as JPEG through `MakepadNative.arcoImagePicked`. The manifest uses a light
theme that keeps the status bar, and the activity paints the status and navigation bars in the
active page color with matching icon contrast. Changes to Android night mode reach Rust through
`arcoThemeChanged` without restarting the activity. The drawing surface asks
for the fastest refresh rate the display offers at its resolution (`Surface.setFrameRate`), as
ordinary views get it; without the request a 90 or 120 Hz phone can hold the app at 60 Hz. The
build writes
`target/makepad-android-apk/arco-mobile/apk/arco_mobile.apk`. Check that it contains
`lib/arm64-v8a/libmakepad.so` and `assets/makepad/makepad_widgets/resources/`.

## Shrink the fonts, add notices, sign for testing and verify

The APK uses the regular and semibold Arco Sans SC subsets in `fonts/`.
`fonts.py` replaces the two Chinese font pairs at their original resource paths
and subsets Noto Color Emoji. Chinese coverage includes GB2312 and Big5 level 1.
Use fontTools 4.60.1. See `third_party/makepad-draw/README.md` for regeneration.

From a staging directory, subset the fonts, add the license files under `assets/licenses/`,
align and sign with a throwaway test key. Keep the release signing key out of this process.

```sh
pip install fonttools==4.60.1
python3 fonts.py apk built.apk arco_mobile.apk   # built.apk from cargo-makepad
python3 notices.py aarch64-linux-android assets/licenses/THIRD_PARTY_NOTICES.txt
cp LICENSE NOTICE assets/licenses/ && cp -r LICENSES assets/licenses/
aapt add arco_mobile.apk assets/licenses/...      # every file under assets/licenses
zipalign -f -p 4 arco_mobile.apk aligned.apk
keytool -genkeypair -keystore test.jks -storetype PKCS12 -alias arco-test -keyalg RSA \
  -keysize 2048 -validity 30 -dname "CN=Arco Mobile test build, O=Not for release"
java -jar apksigner.jar sign --ks test.jks --ks-key-alias arco-test --out test.apk aligned.apk
```

`notices.py` lists every package the app links for the target, with its version, license
expression and license files, and each font Makepad bundles, with the copyright and license the
font states. Then check:

- `zipalign -c -p 4 test.apk` and `apksigner verify --verbose --print-certs test.apk`.
- The fonts under `assets/makepad/makepad_fonts_*` are the subsets: LXGW WenKai about 5 MB per
  weight and Noto Color Emoji under 1 MB.
- `aapt dump badging test.apk`: `dev.arco.mobile`, version `0.1.1`, `sdkVersion:'30'`,
  `targetSdkVersion:'33'`, `native-code: 'arm64-v8a'`, the launcher icon,
  `android.permission.INTERNET` and `android.permission.CAMERA` as the only permissions, and the
  camera as an optional feature.
- `aapt dump xmltree test.apk AndroidManifest.xml`: `allowBackup` and `debuggable` are false.
- The minimum API: every strong import of `libmakepad.so` must exist in the NDK stubs under
  `sysroot/usr/lib/aarch64-linux-android/30/` for its needed libraries (`llvm-readelf
  --needed-libs --dyn-syms`). The native linker uses the API 33 stubs.

## Test on a disposable emulator or device

Installing is a separate, authorized step. Use an isolated arm64 emulator image (API 30 or newer;
x86_64 images with ARM translation also run it) or a test device. Specify its serial in each
`adb -s <serial>` command. Install the test APK, launch `dev.arco.mobile/.MakepadApp`, check that
the launcher stays open and review the log for Java exceptions and native crashes.

Pair through a test relay by scanning the computer's `ARCO1.` invitation, compare the code
groups on both screens, deny once and allow once, then reconnect after killing the app. Pair with
the disposable Arco Core fixture by pasting a link and by typing the host and code.
Relaunch to check that the device kept its credential. Type a draft, kill the app and reopen to
check the draft. Open a long thread and page back to its first item. Turn the network off while a
message is in flight and on again; the draft stays and the message arrives at most once. Answer a
pending approval in its own conversation. Press Back with the keyboard open, with a sheet open, on
an inner screen and on the host list. Scan a QR code with the camera, once with the permission
granted and once denied (the invitation can still be pasted). Check that the status bar shows dark
icons on the page color and that the interface follows the phone's language (Chinese, or English
for another language). Attach a photo taken in portrait
to a message for an agent that accepts images and check it arrives upright. Record the Android
version, ABI and result of each scenario.
