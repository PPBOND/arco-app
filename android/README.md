# Android build and validation

Arco Mobile uses the shared Rust app and Makepad activity. The package is `dev.arco.mobile`,
the minimum Android version is 11 (API 30), and the target is API 33. The pinned Makepad
activity uses API 30 window insets for the keyboard. The manifest allows Internet access
and disables debugging and backups. Arco's Rust transport separately checks and confirms
private LAN HTTP connections.

## Build on the selected NAS

Follow the local `remote-vm` skill to check NAS occupancy and recheck the selected host
before building. Run these commands on that Linux host from an isolated checkout of the
Arco revision being tested. Use a path without spaces for the checkout and isolated tools.

```sh
set -eu
export ARCO_ANDROID_WORK="$(mktemp -d /data/arco-mobile-android.XXXXXXXX)"
export CARGO_HOME="$ARCO_ANDROID_WORK/cargo"
export RUSTUP_HOME="$ARCO_ANDROID_WORK/rustup"
export CARGO_BUILD_JOBS=16
export MAKEPAD_ANDROID_RUST_TOOLCHAIN=nightly-2026-12-14
export MAKEPAD_ANDROID_UNSIGNED_MANIFEST="$PWD/apps/arco-mobile/android/AndroidManifest.xml"
unset CARGO_TARGET_DIR

makepad_rev=1aa19396cc42763865deecbe8b5de2b5ddabc67a
makepad_src="$ARCO_ANDROID_WORK/makepad"
sdk="$ARCO_ANDROID_WORK/sdk"
packager="$ARCO_ANDROID_WORK/tools/bin/cargo-makepad"
git clone --no-checkout https://github.com/wyeworks/makepad "$makepad_src"
git -C "$makepad_src" checkout --detach "$makepad_rev"
git -C "$makepad_src" apply --check --unidiff-zero "$PWD/apps/arco-mobile/android/cargo-makepad.patch"
git -C "$makepad_src" apply --unidiff-zero "$PWD/apps/arco-mobile/android/cargo-makepad.patch"

rustup toolchain install 1.100.1 --profile minimal
rustup toolchain install "$MAKEPAD_ANDROID_RUST_TOOLCHAIN" --profile minimal \
  --target aarch64-linux-android,x86_64-linux-android
cargo +1.100.1 install --path "$makepad_src/tools/cargo_makepad" --root "$ARCO_ANDROID_WORK/tools"
"$packager" android --sdk-path="$sdk" download-sdk
"$packager" android --sdk-path="$sdk" expand-sdk
rustup run "$MAKEPAD_ANDROID_RUST_TOOLCHAIN" rustc -Vv
git rev-parse HEAD

cd apps/arco-mobile
export RUSTUP_TOOLCHAIN="$MAKEPAD_ANDROID_RUST_TOOLCHAIN"
"$packager" android --sdk-path="$sdk" --package-name=dev.arco.mobile \
  --app-label=arco_mobile --abi=aarch64,x86_64 build -p arco-mobile --release --locked
```

The SDK contains Android 33-ext4, Build Tools 33.0.1, NDK 25.2.9519653 and JDK 17.
`cargo-makepad.patch` applies to the pinned tool in the isolated checkout. It uses the
provided manifest, honors the selected Rust toolchain and leaves the APK unsigned when a
custom manifest is supplied. It also emits Java 8 bytecode for the SDK 33 D8 compiler.
The regular Makepad dependency remains pinned in the app lockfile. The build writes
`target/makepad-android-apk/arco-mobile/apk/arco_mobile.apk`.
Check for both `lib/arm64-v8a/libmakepad.so` and `lib/x86_64/libmakepad.so`.

## Add notices and verify a test APK

Copy the unsigned APK to a staging directory. Before signing, add the root `LICENSE`,
mobile `NOTICE`, `LICENSES/Apache-2.0.txt`, and applicable Makepad, font and Cargo
dependency notices under `assets/licenses/`. Use the dependency versions in the mobile
`Cargo.lock`. From the staging directory, run `aapt add <apk> assets/licenses/<file> ...`
and align the result again with `zipalign -f 4 <apk> <aligned-apk>`.

Use a dedicated test keystore with `apksigner sign --ks <test-keystore> --out <test.apk>
<aligned-apk>`. A test key can be generated with JDK 17 `keytool -genkeypair` in the
isolated test directory. Keep the release signing key out of this process.

- `aapt dump badging <test.apk>` should show `dev.arco.mobile`, version `0.1.0`,
  both native ABIs, and `dev.arco.mobile.MakepadApp` as the launcher. Confirm that
  `android.permission.INTERNET` is the sole requested permission.
- `aapt dump xmltree <test.apk> AndroidManifest.xml` should show `allowBackup` and
  `debuggable` set to false. Check `zipalign -c 4 <test.apk>` and
  `apksigner verify --verbose --print-certs <test.apk>`, then record its SHA-256.

## Test on a disposable emulator

Use an existing isolated API 30 or newer emulator and specify its serial in each
`adb -s <emulator-serial>` command. Install the test APK and launch
`dev.arco.mobile/.MakepadApp`. Check that the launcher stays open and review the
emulator log for Java exceptions and native crashes.

Pair with the disposable Arco Core fixture by pasting a link and by typing the host and
code. Relaunch to verify that the device kept its credential. Check the keyboard and draft
in a conversation. Open a long thread and page back to its first item. Disconnect and
restore the emulator's network while a message is in flight, then check that the draft is
present and the message was sent at most once. Answer a pending approval in its own
conversation. Test Android Back with the keyboard visible and hidden. Record the Android
API, ABI and observed result of each scenario.
