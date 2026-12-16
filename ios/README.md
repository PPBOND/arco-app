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

From `apps/arco-mobile` on Apple silicon:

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

The pinned `cargo makepad apple ios … run-sim` writes device metadata and a default permission list,
omits the bundle resource copy and immediately invokes Simulator installation. The Arco bundle
includes `NSLocalNetworkUsageDescription` for user-selected LAN hosts. The Rust transport makes
direct sockets and enforces the shared HTTPS and private-IPv4 rules itself.

## Verification record

The current branch was checked on Windows with PowerShell 7.7.1 and Rust 1.100.1. Kettu listed only
the Windows machine. The configured remote build aliases are Linux targets. Locked Cargo dependency
resolution succeeded for `aarch64-apple-ios-sim`, `x86_64-apple-ios` and `aarch64-apple-ios`, including
Makepad and `security-framework` 3.7.0. `rustc --print cfg` confirmed the simulator ABI for the first
two targets. A Windows smoke check used the real Cargo graphs with stand-ins for `cargo build` and
the Apple tools. It checked the bundle plist for each target, the storyboard XML, the RGB app icon,
the Makepad resource paths and the packaged license files. Xcode compilation, linkage, Simulator
launch and real-device behavior remain unverified.

| Area | Source finding | Verify on iOS |
| --- | --- | --- |
| Keyboard and paste | Makepad implements UIKit text input and sends show/hide events. Its `Window` defaults to `KeyboardView`, while Arco replaces `body` with a plain `View`. | Paste a pairing link, enter a code and type in the composer with the software keyboard open. Check IME composition, Send visibility and layout after dismissing or changing keyboards. The shared layout needs review. |
| Safe area | The pinned Makepad backend reports full `UIScreen.bounds`; the app shell has no UIKit safe-area insets. The launch storyboard only controls the launch surface. | On an iPhone with a sensor cutout and Home indicator, check the header, Send button, dialogs and toasts. Pass native safe-area insets to the shared layout. |
| Background and resume | The pinned iOS delegate registers startup, with no iOS dispatch of Makepad `Foreground`, `Background`, `Pause` or `Resume`. The shared handlers already save state and request a reconnect when those events arrive. | Background while streaming and with an unsent draft. Resume after heartbeat timeout and after changing networks. Check that visibility and reconnect use the existing handlers. The iOS lifecycle bridge needs review. |
| Cold start and recovery | Makepad supplies the sandbox data path, and shared startup reconnects to the most recently used host via Keychain. Drafts are saved during normal UI actions with an ordinary file write. Reconnect recovery uses `recoverOnly` for unresolved sends. Cold start leads to the project list, while a reconnect can reopen the in-memory thread. | Terminate and reopen with a draft and an unresolved send. Check credential isolation, draft recovery and zero duplicate sends. Test LAN permission granted and denied on a device when available. |

The shared behavior findings above go to the dual-platform review. Simulator Keychain behavior and
device Keychain behavior need separate verification with a development bundle.
