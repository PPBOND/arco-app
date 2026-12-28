# Working on Arco Mobile

Arco Mobile is the Android and iOS app for [Arco](https://github.com/PPBOND/arco). One Rust code
base serves both platforms: [`core`](core) holds the protocol client and the conversation state,
[`app`](app) the Makepad screens and the platform bridges. The desktop app, the core server and
the relay live in the Arco repository. This repository takes `arco-proto` and the relay crates
from it at the revision in [`Cargo.toml`](Cargo.toml).

## Find the right layer

| Change | Start here | Check alongside it |
| --- | --- | --- |
| Pairing, relay, transport | `core/src/relay.rs`, `pairing.rs`, `net.rs` | Arco's relay design (`docs/design/relay`) and `SECURITY.md` |
| Conversation state | `core/src/session.rs`, `timeline.rs`, `drafts.rs` | `core/src/session_tests.rs`, `core/tests/real_core.rs` |
| Screens and style | `app/src/screens`, `app/src/kit`, `app/src/style.rs` | Both languages (`core/src/i18n.rs`), narrow screens, long labels |
| Android text input and activity | `android/java/`, `android/makepad.patch` | `android/keyboard-test/check.sh` on an emulator; simulations are not enough |
| Android | `android/`, `mod android` in `app/src/platform.rs` and `app/src/secrets.rs` | [Android guide](android/README.md) |
| iOS | `ios/`, `mod ios` in `app/src/platform.rs`, `mod apple` in `app/src/secrets.rs` | [iOS guide](ios/README.md) |

## Preserve user intent and data

- Speak the Arco protocol exactly. Change wire types in the Arco repository first, then move the
  revision here. Never copy protocol definitions into this repository.
- Send exactly what the user submits. Never inject text and never replay an unconfirmed send; a
  lost answer is checked with `recoverOnly`.
- Keep sessions and relay device keys in the Android Keystore or the iOS Keychain. Never log them,
  an invitation or a prompt.
- Show every user-facing text in Chinese and English through `tr!` and `trf!`.

## Makepad notes

- `Sdf2d::box` and `RoundedView` draw a corner of twice the given radius.
- A hidden `Label` keeps its space; hide its parent `View` instead.
- Write a color that starts with a digit and ends in `E` as `#x…`, or Rust's lexer rejects it.
- Phone packages carry the font subsets of `fonts.py`; the app's own text must stay covered.

## Verify the changed behavior

Work from the repository root with PowerShell 7 on Windows. Run
`cargo test --locked --workspace` and
`cargo clippy --locked --workspace --all-targets -- -D warnings`. The real-core tests and the
packaging steps are in the [README](README.md) and the platform guides. Report what ran, the
machine and the result, and keep simulated checks apart from device runs.

## Submit

Write code, comments, engineering docs and commit subjects in English. Use small imperative
commits without AI attribution, signed off. Never commit SDK trees, keystores, profiles or build
outputs.
