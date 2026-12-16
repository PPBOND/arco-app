# Arco Mobile

Arco Mobile shows the conversations of a paired Arco host on Android and iOS. One Rust code base
serves both platforms: the protocol and state live in [`core`](core), and the Makepad interface
lives in [`app`](app). It is a separate Cargo workspace with its own lockfile, so nothing here
changes the desktop build at the repository root.

The phone is a thin client of the real Arco core. It pairs over `POST /api/auth/pair`, connects to
`/api/ws`, completes `app.hello` and then uses the paired-device subset of the
[protocol](../../docs/API.md). Agents, tools, files and approvals stay on the host. The phone
never starts a model request, runs a tool, injects text or calls a desktop-only method.

```mermaid
flowchart LR
    subgraph Phone["Phone (Android or iOS)"]
        UI["app: Makepad screens<br/>+ Moly Kit chat widgets"]
        Session["core::session<br/>state machine (sans-IO)"]
        Net["core::net<br/>TLS + WebSocket thread"]
        Store["app::secrets<br/>Keystore / Keychain"]
        UI <--> Session
        Session <--> Net
        UI --> Store
    end
    subgraph Host["Arco host"]
        Core["arco-core server<br/>auth, RPC, history"]
        Agents["Installed agents"]
        Core --> Agents
    end
    Net -- "HTTPS pair + WSS /api/ws<br/>(plain HTTP only for a private LAN address)" --> Core
```

## Layout

| Path | Contents |
| --- | --- |
| `core/src/pairing.rs` | Pairing links, origin checks, code and device-name rules, pair responses |
| `core/src/net.rs` | TLS (rustls + ring + Mozilla roots), `/api/auth/*`, the WebSocket thread, heartbeats and backoff |
| `core/src/rpc.rs` | Frames, typed replies, tolerant decoding of unknown timeline items |
| `core/src/session.rs` | Lists, the open thread, drafts and delivery receipts, approvals, options, workspace previews |
| `core/src/timeline.rs` | Ordered items, `seq` checks, streaming deltas in place, older pages |
| `core/src/hosts.rs` | Paired hosts on disk and the secret-store interface |
| `core/tests/real_core.rs` | End-to-end checks against a real Arco core |
| `app/src/app.rs` | Shell, navigation, pairing, connection lifecycle, persistence |
| `app/src/screens/` | Hosts, pairing, projects, threads, chat, new conversation, files and preview |
| `app/src/kit/` | Chat widgets adapted from Moly Kit (Apache-2.0, see [NOTICE](NOTICE)) |
| `app/src/secrets.rs` | Credential storage per platform |
| `app/examples/dev_seed.rs` | Pairs a desktop development build with a local core |

## Behavior worth knowing

- **Pairing.** The phone accepts `https://` hosts, and `http://` only for a private or loopback
  IPv4 address, which is Arco's local network listener. That case needs an explicit "I trust this
  network". The code goes only to the origin shown on screen. A session proposal is reused while
  origin, code and name stay the same, so a retry after a lost answer recovers the device without
  another code. One pairing per origin; removing a host revokes the device on the host first when
  connected.
- **Credentials.** Each host has its own credential: an Android Keystore AES-GCM key wraps it on
  Android, the Keychain (`AfterFirstUnlockThisDeviceOnly`, not synchronized) keeps it on iOS, and
  DPAPI protects it in Windows development builds. `hosts.json` holds no secret. A `401` from
  `/api/auth/session` after a refused `app.hello` deletes the credential.
- **History.** A thread opens on its newest 100 items. Older pages load as the reader scrolls up,
  with `snapshotSeq` from the open, and the first visible line stays in place. Events apply only
  in `seq` order; a gap, `app.resync` or `history_changed` reopens the thread. Streaming text is
  appended to the item in place.
- **Sending.** Every message gets a new `clientMessageId`. If the answer is lost, the phone asks
  again with `recoverOnly: true` once the host is reachable and never resubmits on its own. When
  the host cannot confirm, the text stays in the composer and only an explicit "Send as a new
  message" sends it again. Drafts and receipts survive app restarts.
- **Approvals and options.** Only a request still pending in the open thread can be answered, and
  only with its own option or question IDs. A choice the agent marks as relaxing safeguards needs
  a confirmation. A refused option change restores the last confirmed value.
- **Files.** Browsing, file previews and single-file Git diffs are read-only and limited by the
  host to known project roots. Attaching a file inserts `@path` and a `file` block; the agent reads
  it on the host. The phone uploads no files.

## Pinned upstream

| Component | Version |
| --- | --- |
| Makepad | `wyeworks/makepad` at `1aa19396cc42763865deecbe8b5de2b5ddabc67a`, the revision Moly v0.2.4 ships on Android and iOS |
| Moly Kit (adapted source) | `moly-ai/moly-ai` v0.2.4, commit `33b09e82` |
| cargo-makepad | the same Makepad revision |

Moly Kit is not a Cargo dependency. Its chat, message list, prompt input and Markdown widgets
were copied into `app/src/kit` and adapted, which leaves out AITK, MCP, realtime and model clients.

## Test

Run from `apps/arco-mobile` with PowerShell 7 on Windows or a POSIX shell elsewhere.

```text
cargo test --locked -p arco-mobile-core
cargo test --locked -p arco-mobile
```

The real-core tests drive the production pairing, transport and session against the `websocket`
test binary of `arco-core`, which serves the real HTTP and WebSocket endpoints with a fake agent.
No agent CLI runs and no quota is used.

```text
# repository root (prepare the CPUI SDK first: node apps/windows-cpui/prepare-sdk.mjs)
cargo test --locked -p arco-core --test websocket --no-run
# apps/arco-mobile, with the printed path of the websocket test binary
ARCO_CORE_FIXTURE=<path> cargo test --locked -p arco-mobile-core --test real_core -- --ignored --test-threads=1
```

They cover pairing over LAN HTTP and over HTTPS through a TLS proxy with a test CA (the Mozilla
roots must refuse it), history paging to the first item with a constant `snapshotSeq`, workspace
listing, Git status, a diff and a refused path, a new conversation with streaming and approval,
a model change, Stop, receipt recovery without resending, the refusal of a desktop-only method
for a paired device, and revocation.

## Run on the desktop

The desktop binary is for development only. It keeps its data in `ARCO_MOBILE_HOME` (or
`%APPDATA%\ArcoMobileDev`) and uses DPAPI for credentials on Windows.

```text
cargo run -p arco-mobile
# pair with a local core started as: <websocket test binary> --workspace-review-fixture <empty dir>
cargo run -p arco-mobile --example dev_seed -- http://127.0.0.1:<port>/#token=<token> <data dir>
ARCO_MOBILE_HOME=<data dir> cargo run -p arco-mobile
```

## Build for Android

[cargo-makepad](https://github.com/wyeworks/makepad/tree/1aa19396cc42763865deecbe8b5de2b5ddabc67a/tools/cargo_makepad)
installs the SDK 33 platform, build tools 33.0.1, NDK 25.2.9519653, JDK 17 and a nightly Rust
toolchain with the Android target. Keep its SDK in an isolated directory.

```text
cargo install --locked --git https://github.com/wyeworks/makepad --rev 1aa19396cc42763865deecbe8b5de2b5ddabc67a cargo-makepad
cargo makepad android --sdk-path=<isolated sdk dir> install-toolchain
cargo makepad android --sdk-path=<isolated sdk dir> --package-name=<reverse-DNS id> --app-label=Arco build -p arco-mobile --release
```

cargo-makepad writes the APK under `target/makepad-android-apk/`. Before calling it
installable, check what cargo-makepad's default manifest adds: it marks the app `debuggable` and
`allowBackup`, requires Bluetooth LE and MIDI hardware features, and requests permissions this app
does not use (location, Bluetooth, audio, media, all packages). Arco Mobile needs `INTERNET`
(and `CAMERA` only if QR scanning is added). Release signing is outside this repository.

## Build for iOS

iOS needs macOS with Xcode. cargo-makepad builds the same crate:

```text
cargo makepad apple ios install-toolchain
cargo makepad apple ios --org=<org id> --app=arco-mobile run-sim -p arco-mobile --release
```

Raw sockets are not subject to App Transport Security, but iOS asks for local network access
before a socket reaches a LAN address; the bundle needs `NSLocalNetworkUsageDescription` for LAN
hosts. Credentials use the Keychain through `security-framework`.

## Platform ownership

| Area | Files | Change by |
| --- | --- | --- |
| Shared protocol and state | `core/**` | Both platforms; keep `cargo test -p arco-mobile-core` green |
| Shared screens and widgets | `app/src/app.rs`, `state.rs`, `render.rs`, `style.rs`, `screens/**`, `kit/**` | Both platforms; agree on changes |
| Android bridge | `app/src/secrets.rs` (`mod android`), new files under `android/` (manifest, icons, packaging) | Android |
| iOS bridge | `app/src/secrets.rs` (`mod apple`), new files under `ios/` (Info.plist entries, icons, packaging) | iOS |

## Not in this version

- QR scanning. Paste the link (long-press the field) or type the address and code. Makepad's
  camera input plus a QR decoder can feed `pairing::parse_link` later.
- Sending phone photos. `imageInput` agents receive host files only; a photo picker needs a
  platform bridge.
- Translations and a dark theme; the interface is English and light.
- Image previews of host files, queued-message editing, forks, rollback, search and usage views.
