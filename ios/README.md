# Arco Mobile for iOS

The iOS bundle runs the `arco-mobile` binary. `app/src/main.rs` calls the same Makepad app that
Android starts through its JNI entry. Screens, networking and protocol state come from the same
Rust crates. The bundle uses `dev.arco.mobile`, supports iPhone in portrait and targets iOS 17.5 or
later, matching the minimum in the pinned Makepad revision. It packages Arco's existing artwork,
the Makepad resources and the mobile license notices.

## Build on macOS

Use macOS with a full Xcode installation and its iOS SDK. Start with Xcode 26.x and the iOS
Simulator SDK. The Makepad revision uses the application delegate to create the window and does
not implement `UIScene`. Verify compatibility before choosing a newer SDK. Use Python 3 and the
repository Rust toolchain (stable, 1.100 or later).

From the repository root on Apple silicon:

```sh
xcodebuild -version
xcrun --sdk iphonesimulator --show-sdk-path
rustup target add aarch64-apple-ios-sim
python3 ios/build.py
```

On an Intel Mac with a compatible Xcode, install `x86_64-apple-ios` instead. The script chooses the
simulator target for the active architecture, uses `Cargo.lock` and compiles the launch storyboard and
icon catalog with Xcode. It prints the new `.app` path under `target/arco-ios/` on success. A separate
device build uses `rustup target add aarch64-apple-ios` and `python3 ios/build.py --device`. Both
commands assemble the bundle without invoking signing, Simulator installation or device installation.
Each bundle carries `THIRD_PARTY_NOTICES.txt` from `notices.py` for its target, next to `LICENSE`,
`NOTICE` and `LICENSES/`.

For `aarch64-apple-ios-sim` the pinned Makepad sets `apple_sim` and loads its resources from the
crates' source folders instead of the bundle, so that simulator app runs only on the Mac that built
it. Check bundle resources with the device build or with
`python3 ios/build.py --simulator-target x86_64-apple-ios`.

The pinned `cargo makepad apple ios … run-sim` writes device metadata and a default permission list,
omits the bundle resource copy and immediately invokes Simulator installation. The Arco bundle
includes `NSLocalNetworkUsageDescription` for user-selected LAN hosts and `NSCameraUsageDescription`
for scanning the relay invitation or pairing QR code, in English and in `zh-Hans.lproj`. The
build replaces Makepad's Chinese and emoji fonts in the bundle with the subsets of `fonts.py`,
which needs fontTools (`pip install fonttools==4.60.1`). The Rust
transport makes direct sockets and enforces the shared HTTPS and private-IPv4 rules itself; relay
connections verify the relay's certificate with the platform verifier. The interface language
follows the first of `NSLocale.preferredLanguages`. The scan screen asks for the camera with
`requestAccessForMediaType:` and starts it only once access is granted, because the pinned Makepad
capture session cannot start without it. Phone images come from `UIImagePickerController` (photo
library, no permission prompt on iOS 11 and later), drawn upright at most 1568 px long and
encoded as JPEG.

## Verification record

Checked on Windows with PowerShell 7.7.1 and Rust 1.100.1; no macOS or Xcode was available.
`cargo check --locked -p arco-mobile` passes for `aarch64-apple-ios` and `aarch64-apple-ios-sim`
with the Rust standard library for those targets. That type-checks the shared app, the Keychain
store and the bridges for the safe area, lifecycle notifications, the camera permission and the
image picker, but nothing is linked or run: ring's C code was compiled for the
check with LLVM's clang and three header stand-ins (`TargetConditionals.h`, `string.h`, `assert.h`)
in place of the iOS SDK. An earlier Windows smoke check ran the bundle assembly with stand-ins for
`cargo build` and the Apple tools. Xcode compilation, linkage, Simulator launch, Keychain and device
behavior remain unverified.

| Area | Current state | Verify on iOS |
| --- | --- | --- |
| Keyboard and paste | The window keeps Makepad's `KeyboardView`, which lifts the composer above the keyboard. | Paste a pairing link, enter a code and type in the composer with the software keyboard open. Check IME composition, Send visibility and layout after dismissing or changing keyboards. |
| Safe area | The pinned backend reports full `UIScreen.bounds`. At startup and on every geometry change the app reads the window's `safeAreaInsets` through key-value coding and pads the shell by the top and bottom insets. | On an iPhone with a sensor cutout and Home indicator, check the header, Send button, dialogs and toasts. |
| Background and resume | The pinned iOS delegate registers startup only, so Makepad never sends `Foreground`, `Background`, `Pause` or `Resume` on iOS. The app observes `UIApplicationDidEnterBackgroundNotification` and `UIApplicationWillEnterForegroundNotification` itself and runs the shared handlers: the host is told the screen is hidden or visible, and the connection retries at once on return. Drafts and receipts are saved on every change anyway. | Background while streaming and with an unsent draft. Resume after a network change and check the reconnect is immediate. |
| Camera and photos | The scan screen and the image picker are wired as described above. | Scan with the permission granted, denied and asked for the first time; pick a portrait photo and check it arrives upright. |
| Cold start and recovery | Startup reconnects to the most recently used host via the Keychain and checks unresolved sends with `recoverOnly`. | Terminate and reopen with a draft and an unresolved send. Check credential isolation, draft recovery and zero duplicate sends. Test LAN permission granted and denied on a device. |

Simulator Keychain behavior and device Keychain behavior need separate verification with a
development bundle.
