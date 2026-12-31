# Android build and validation

Arco Mobile uses the shared Rust app and the Makepad activity. The package is `dev.arco.mobile`,
the minimum Android version is 11 (API 30) and the target is API 33. The pinned Makepad activity
uses API 30 window insets for the keyboard. The manifest asks for Internet access, for the
camera, which only scans the relay invitation or pairing QR code and is optional hardware, for
notifications and the foreground service behind them, and for biometrics behind the app lock. It
disables debugging and backups and uses Arco's launcher icons. Other apps can share text and
pictures with Arco, and read the files the user shares from it. The camera and notification
permissions are requested when the scan screen opens and when notifications are turned on. Arco's
Rust transport separately checks and confirms private LAN HTTP connections.

The APK carries `arm64-v8a` only, like Moly's. The pinned Makepad does not compile for
`x86_64-linux-android`: `platform/src/os/linux/openxr_sys.rs` assumes `c_char` is `u8`.

## What is changed in Makepad

`android/prepare.py` turns a checkout of the pinned revision into the one the package is built from,
and updates the vendored crates the app compiles. The Java and the Rust half only fit together, so
always build both from the same run.

| Source | Purpose |
| --- | --- |
| `cargo-makepad.patch` | The packager's settings, listed below, and the activity's image picker, bars and refresh rate |
| `makepad.patch` | The platform and widget crates: surface, activity, shaders, glyph uploads and `TextInput`, and the activity's calls into them |
| `java/…/ImeEditor.java` | The text field the keyboard edits |
| `java/…/KeyboardInsets.java` | How much of the surface the keyboard covers, on every frame |
| `java/…/ExitReport.java` | Why the app last ended by itself |
| `java/…/PhoneServices.java` | Haptics, the screen lock and notifications, for Rust, and the splash until the first frame |
| `java/…/TextPage.java` | A page with one text, to choose a part of it with Android's handles |
| `java/…/VideoPage.java` | Plays a project file or a direct web video with Android's controls |
| `java/…/LimitsWidget.java` | The plan limits on the home screen, as the app read them last |
| `java/…/WatchService.java` | Keeps the process and its connection while something goes on in the background |
| `java/…/EntryActivity.java` | Passes shares of other apps and launcher shortcuts on to the running activity |
| `java/…/Exchange.java` | Takes shared text and pictures, shares and saves files |
| `java/…/ExchangeFiles.java` | The files other apps may read once the user shared them |

### Text input

While a field is open, `ImeEditor` holds its text, and nothing else does. Keyboards and key events
change it there, in order, and each finished edit reaches Rust as one snapshot. Rust has two calls:
`openEditor` starts a session with a text, `selectInEditor` moves the caret. A session number keeps
edits of an earlier field out, an edit number drops a caret move the user has already typed past.
Offsets between the two count UTF-16 units. A few things only a real Android shows:

- Android may ask for another `InputConnection` and drop it, when it binds a keyboard. The connection
  the keyboard uses is then not the newest one. Every connection of a session stays valid until
  Android closes it.
- Chinese keyboards send digits as key events. These have to change the same text as commits do;
  handled in Rust they overtake each other, and characters are lost or doubled.
- One request shows the keyboard. A second one while it slides in makes some keyboards flicker.

The manifest sets `adjustNothing`. The page makes room for the keyboard itself (`KeyboardSpace` in
`app/src/kit`), because resizing the surface would rebuild it on every tap into a field.

### Surface, activity and shaders

- The app outlives its activity. The manifest lists every configuration change, but Android still
  recreates the activity for some, such as the colors of a new wallpaper. The render thread then keeps
  running and gets the next activity and its surface.
- `surfaceDestroyed` waits until the render thread let go of the surface. Without one nothing is drawn.
- A driver may refuse a cached shader program, without giving a reason. It is compiled again. Release
  builds abort on a panic, so nothing on these paths may unwrap what a driver or Java returns.
- Makepad prepares every shader for a headset too. On a phone that took 540 MB, see `opengl.rs`.
- The 4096 × 4096 glyph atlas uploads only the rows that changed.

## Build

Run the build on the selected NAS (see the local `remote-vm` skill) or, when no NAS is reachable,
on a Windows machine in an isolated directory. Use a path without spaces for the checkout and
tools. Everything below stays inside one work directory: an isolated `RUSTUP_HOME`, the Makepad
checkout and the SDK. Cargo's download cache may be shared.

```sh
# 1. Rust 1.100.1 with the Android target, in an isolated rustup home
export RUSTUP_HOME="$WORK/rustup"
rustup toolchain install 1.100.1 --profile minimal --target aarch64-linux-android

# 2. The pinned Makepad revision with Arco's changes, and cargo-makepad from it
git clone --no-checkout https://github.com/wyeworks/makepad "$WORK/makepad"
git -C "$WORK/makepad" checkout --detach 1aa19396cc42763865deecbe8b5de2b5ddabc67a
python3 android/prepare.py "$WORK/makepad" "$WORK/vendor"   # the vendor directory of `cargo vendor`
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

The app has to resolve `makepad-platform` and `makepad-widgets` from that vendor directory (a
`[source]` replacement in `.cargo/config.toml`). Cargo takes vendored crates for immutable: remove
their build output after `prepare.py` changed them, or the package keeps the old ones.

To read crash reports later, build with `CARGO_PROFILE_RELEASE_STRIP=none` and
`CARGO_PROFILE_RELEASE_DEBUG=line-tables-only`, keep that `libmakepad.so` and package a copy that
`llvm-strip --strip-all` made. `llvm-symbolizer` turns the addresses of a report into source lines.

On Windows the host toolchain is `1.100.1-x86_64-pc-windows-gnu` with LLVM-MinGW on `PATH`, and
`MAKEPAD_ANDROID_RUST_TOOLCHAIN` names it in full. Put `System32` first on `PATH` there, so
cargo-makepad's `tar` is the Windows one that reads zip files.

Why each setting matters:

| Setting | Reason |
| --- | --- |
| `MAKEPAD=stable` | cargo-makepad otherwise sets `MAKEPAD=lines`, which needs nightly Rust for `proc_macro_span`. The token only adds line information for live design. |
| `CARGO_BUILD_BUILD_DIR` | cargo-makepad finds Makepad's fonts and icons through `<crate>.path` files that build scripts write next to `OUT_DIR`. A Cargo configuration with a separate `build.build-dir` moves them, and the APK then ships without fonts. |
| `MAKEPAD_ANDROID_UNSIGNED_MANIFEST` | Uses this manifest and leaves the APK unsigned. |
| `MAKEPAD_ANDROID_RES` | Overlays Arco's launcher icons and shortcuts, start theme, notification icon and widget on Makepad's resources. |

`cargo-makepad.patch` changes the pinned tool as follows. It applies the settings above, compiles
the activity as Java 8 bytecode for the SDK 33 D8, converts every class javac writes for the
activity to DEX (the upstream list names anonymous classes by number) and looks one directory
deeper for the `.path` files that newer Cargo writes. Android's own Back action no longer runs
before the app sees the key. Back closes a sheet or goes back a screen; with nothing left, the app
moves its task to the back through the activity, like Android does for launcher activities. The
activity gains `arcoPickImage`: the system picker (`ACTION_GET_CONTENT`, no storage permission)
returns one image, which is decoded at most 1568 px long, turned upright by its EXIF orientation
and handed to Rust as JPEG through `MakepadNative.arcoImagePicked`. The manifest's theme shows
the night sky until the first frame, and the activity paints the status and navigation bars in the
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
- `aapt dump badging test.apk`: `dev.arco.mobile`, version `0.1.4` (code `4`), `sdkVersion:'30'`,
  `targetSdkVersion:'33'`, `native-code: 'arm64-v8a'`, the launcher icon,
  `INTERNET`, `CAMERA`, `POST_NOTIFICATIONS`, `FOREGROUND_SERVICE` and `USE_BIOMETRIC` as the only
  permissions, and the camera as an optional feature.
- `aapt dump xmltree test.apk AndroidManifest.xml`: `allowBackup` and `debuggable` are false.
- The minimum API: every strong import of `libmakepad.so` must exist in the NDK stubs under
  `sysroot/usr/lib/aarch64-linux-android/30/` for its needed libraries (`llvm-readelf
  --needed-libs --dyn-syms`). The native linker uses the API 33 stubs.

## Test on a disposable emulator or device

Installing is a separate, authorized step. Use an isolated arm64 emulator image (API 30 or newer;
x86_64 images with ARM translation also run it) or a test device. Specify its serial in each
`adb -s <serial>` command. Install the test APK, launch `dev.arco.mobile/.MakepadApp`, check that
the launcher stays open and review the log for Java exceptions and native crashes.

`android/keyboard-test/check.sh` checks text input and the activity's life there: random typing next
to a plain Android editor, keyboards that are switched or killed, configuration changes, a recreated
activity and pasted emoji. It also taps the composer with a finger that has a size, picks a picture,
and types while a message is on its way: `input tap` reports a point, and phones failed where it
passed. It uses a scriptable keyboard that makes the calls real ones make. Run it on the oldest and
the newest Android the app supports after every change to `makepad.patch`, `java/` or the composer:
simulated services have passed where phones failed.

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
