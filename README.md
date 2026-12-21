# Arco Mobile

Arco Mobile shows the conversations of a paired Arco host on Android and iOS. One Rust code base
serves both platforms: the protocol and state live in [`core`](core), and the Makepad interface
lives in [`app`](app). The desktop app, the core and the relay live in the
[Arco repository](https://github.com/PPBOND/arco). The RPC types and relay transport come from
the same Arco revision pinned in [Cargo.toml](Cargo.toml). Use a v3 relay and a v3 host.

The phone is a thin client of the real Arco core. It reaches a computer in one of two ways:

- **Through an Arco relay** (recommended, the path of the Kotlin and Swift controllers in
  [`apps/mobile`](https://github.com/PPBOND/arco/blob/main/apps/mobile/README.md)). The phone
  scans or pastes the temporary `ARCO1.` invitation the computer shows under Settings → Remote
  access → Add device, pairs with a fresh device key
  through a Noise handshake while both screens show the same five code groups, and afterwards
  authenticates every connection with that key, pinned to the computer's public key. The relay
  forwards encrypted records only. Transport, invitations and Noise come from
  [`arco-relay-client`](https://github.com/PPBOND/arco/tree/main/crates/arco-relay-client),
  shared with the desktop and the other controllers; see
  [the relay design](https://github.com/PPBOND/arco/blob/main/docs/design/relay/native_clients.md).
- **Directly** to a computer that serves paired devices itself (Tailscale Serve, a reverse proxy
  or the local network): `POST /api/auth/pair`, then `/api/ws` with the session.

The relay uses binary control, authentication and RPC packets. Direct connections use JSON. Both use the paired-device subset of the
[protocol](https://github.com/PPBOND/arco/blob/main/docs/API.md). Agents, tools, files and
approvals stay on the host. The phone never starts a model request, runs a tool, injects text or
calls a desktop-only method.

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
    Net -- "Noise over the relay (WSS /v3/connect)<br/>or HTTPS pair + WSS /api/ws" --> Core
```

## Layout

| Path | Contents |
| --- | --- |
| `core/src/pairing.rs` | Direct pairing links, origin checks, code and device-name rules, pair responses |
| `core/src/relay.rs` | Relay invitations, the stored device key and route, relay pairing |
| `core/src/net.rs` | Routes (relay or direct), TLS (rustls + ring + Mozilla roots), `/api/auth/*`, the connection thread, heartbeats with their round trips, and backoff |
| `core/src/i18n.rs` | The interface language and the `tr!` / `trf!` translations |
| `core/src/rpc.rs` | Frames, typed replies, tolerant decoding of unknown timeline items |
| `core/src/session.rs` | Lists, running and waiting conversations, the open thread, drafts and delivery receipts, send modes, the queue, approvals, options, workspace previews |
| `core/src/thread_ops.rs` | Operations on the open conversation: fork, edit from a message, file rewind, side questions, find, taking a queued message back, `@` suggestions, sub-conversations, failure acknowledgement |
| `core/src/options.rs` | Which option is the model, the reasoning effort and the access mode; effort levels as segments |
| `core/src/media.rs` | Inline images of messages, tool results and Markdown `data:` links |
| `core/src/timeline.rs` | Ordered items, `seq` checks, streaming deltas in place, older pages |
| `core/src/drafts.rs` | Drafts, send receipts and messages on their way back on disk, written before a submit, an edit or a take-back leaves |
| `core/src/hosts.rs` | Paired hosts on disk and the secret-store interface |
| `core/src/workbench.rs` | Search hits, the archived list, folders, Git history and this phone's pairing as the host lists it; their replies |
| `core/src/session_work.rs` | The session's requests for search, conversation and project changes, folders, Git history and the device view |
| `core/tests/real_core.rs` | End-to-end checks against a real Arco core |
| `app/src/app.rs` | Shell, navigation, pairing, connection lifecycle, persistence |
| `app/src/screens/` | Hosts, pairing, projects, threads, chat with its menus and panels (`chat_actions.rs`), new conversation, files and preview, the option sheets, the picture viewer, search, archived conversations, settings, Git history, the folder picker, the long-press menus, usage (`usage.rs`), the frame of a computer's tabs (`chrome.rs`), the changes tab and the overview |
| `app/src/workbench.rs` | What the search, management, Git and settings screens ask for, and the saved interface language |
| `app/src/kit/` | Chat widgets adapted from Moly Kit (Apache-2.0, see [NOTICE](NOTICE)) |
| `app/src/render.rs` | Timeline grouping, step and work summaries, Markdown reshaped for the Markdown view |
| `app/src/images.rs` | JPEG and PNG pictures decoded into textures, scaled down for thumbnails |
| `app/src/secrets.rs` | Credential storage per platform |
| `app/src/platform.rs` | Image picker, camera permission, Back, preferred language, iOS safe area and lifecycle bridges |
| `app/src/scan.rs` | Finding the relay invitation or pairing link in camera frames |
| `app/src/style.rs` | Colors, type sizes, corner radii and shared controls (group cards, the limit ring, the context pie) in the light style of Kettu's phone app |
| `app/examples/dev_seed.rs` | Pairs a desktop development build with a local core |
| `notices.py` | Writes THIRD_PARTY_NOTICES.txt for a build target from `cargo metadata` |
| `fonts.py` | Replaces Makepad's Chinese and emoji fonts in a phone package with subsets |
| `third_party/makepad-draw` | Makepad's draw crate with one smaller glyph size for every text, built in place of the git copy (see its README) |
| `third_party/makepad-code-editor` | Makepad's code editor crate, whose grid gives CJK characters and emoji two cells, built in place of the git copy (see its README) |

## Behavior worth knowing

- **Relay pairing.** An invitation is accepted raw (`ARCO1.…`) or as the fragment of a browser
  link; the link is never opened. The phone shows the relay address first, then generates a
  device key and stores it, with the route, in the secret store before any pairing message
  leaves. The invitation leaves the form at once and is never stored. While the computer waits
  for approval both screens show the same code groups. If the answer is lost, the computer stays
  listed as waiting and the next connection it accepts completes the pairing; if the relay could
  not be reached at all, nothing reached the computer and the waiting entry is removed again. A
  computer is identified by its key on its relay, so several computers can share one relay.
- **Relay connections.** `app.hello` carries no session; its answer must name a remote client of
  this protocol and `relayActionsV1`, or the connection stops. A thread opens with its approval
  guards (`incarnation`, `turnId`, one `actionId` per pending request) and refreshes them with
  `threads.relayActions` after events that change them. An answer names the incarnation and the
  action ID it was shown with, a stop names the turn, so neither can reach a replaced session or a
  later turn. A request the host does not list can only be handled on the computer. A refused key
  stops reconnecting but keeps the key: retry, or remove the computer and pair again.
- **Direct pairing.** The phone accepts `https://` hosts, and `http://` only for a private or loopback
  IPv4 address, which is Arco's local network listener. That case needs an explicit "I trust this
  network". The code goes only to the origin shown on screen. A session proposal is reused while
  origin, code and name stay the same, so a retry after a lost answer recovers the device without
  another code. One pairing per origin; removing a host revokes the device on the host first when
  connected. On a phone the pairing screen can also scan the QR code the desktop shows: the
  camera only fills in the link, and the user still checks the address and pairs. Each `app.hello` answer, on every reconnect, must name a remote client of this
  protocol version, or the connection stops before any request. A link that carries no code clears
  a code an earlier link filled in, and plain HTTP trust covers one address only. A pairing that
  completes after the user left the form is kept and listed but does not switch hosts.
- **Credentials.** Each host has its own credential, a session or a relay device key: an Android
  Keystore AES-GCM key wraps it on Android, the Keychain (`AfterFirstUnlockThisDeviceOnly`, not
  synchronized) keeps it on iOS, and DPAPI protects it in Windows development builds.
  `hosts.json` holds no secret; for a relay computer it keeps the computer's public key. A `401`
  from `/api/auth/session` after a refused `app.hello` deletes a direct session.
- **Language.** The interface is Simplified Chinese, or English when the phone's preferred
  language is another one, like the Kotlin and Swift apps. Desktop builds read `ARCO_MOBILE_LANG`
  (for example `en`). Agent output, file names and the agent's own option labels are shown as the
  host sends them.
- **History.** A thread opens on its newest 100 items. Older pages load as the reader scrolls up,
  with `snapshotSeq` from the open, and the first visible line stays in place. Events apply only
  in `seq` order; a gap, `app.resync` or `history_changed` reopens the thread. Streaming text is
  appended to the item in place. A change to an item older than the loaded pages waits for its
  page, so paging never skips history. More than 2048 queued thread events, for example after the
  app sat in the background, reload the thread from one snapshot instead of replaying each.
- **Sending.** Every message gets a new `clientMessageId`. Its receipt (ID, target, content) is
  saved to storage before the request leaves; if that write fails the message is not sent and the
  text stays. If the answer is lost, the phone asks again with `recoverOnly: true` once the host is
  reachable and never resubmits on its own. When the host cannot confirm, only an explicit "Send as
  a new message" sends the same content again, to the conversation or project, agent and options it
  was meant for. Typing is saved in batches up to 250 ms apart, with an immediate flush on
  background, disconnect and submit. The new-conversation draft belongs to its
  project. A confirmed start opens the new conversation only if the user is still on its form.
- **A running turn.** Like Kettu's composer, the send button stops the turn while nothing is
  typed. Once something is typed it steers the turn (`threads.send` with `mode: steer`) for agents
  that take input mid-turn (`midTurnInput`), or queues it (`mode: queue`) for the others, with a
  separate Stop beside it; holding the button offers both. The host still decides: a turn that
  cannot take input, for example while it waits for an approval, queues the message. Only the
  first submit names a mode; a `recoverOnly` check never does. As in Kettu, the round button's
  face says which: an arrow, a bolt or the queue mark on blue, a white square on black, three dots
  while a message is on its way, and grey with nothing to send.
- **Stop and the queue.** Stop stays available while the user types. Messages waiting for the
  current turn can be sent into it now (`threads.steerQueued`), taken back one by one
  (`threads.cancelQueued`) or moved back into the composer for editing (`threads.editQueued`);
  the host decides who may, and a refused steer keeps the message queued. Stopping with messages
  queued asks first, since ordinary conversations clear the queue
  on Stop. A new turn or a changed queue invalidates the previous confirmation. A successful
  queue operation stays locked until the updated queue arrives. Like Kettu's, the queue strip
  above the composer shows the first waiting message and the count, and unfolds to every message
  with its actions.
- **Conversation operations.** A long press on a line opens what it offers, like Kettu's message
  menu: copy; fork from here (`threads.fork` at the turn, once the turn ended), which opens the new
  conversation; edit from here (`threads.rollback`), which asks first and takes the message and every
  later turn out of the conversation, while `lastSeenUserMessageId` names the newest message seen
  when asking, so the host refuses if a newer one arrived before the confirmation; and rewind files
  to the message (`threads.rewindFiles`), which lists what would change first when the agent can
  check (`dryRun`). Closing the dialog does not stop a rewind under way, and sending waits until it
  ends. Only what the agent reports (`fork`,
  `historyEdit`) is offered, and only while no turn runs. A message taken back from the queue or edited
  from goes into the draft ahead of what the user typed, and sending waits until it is there; when
  the answer is lost the text stays in the draft and the user is told to check. Tapping the title
  opens the conversation menu: find (`threads.find`, history not loaded yet included; a match on an
  older page loads the pages up to it before the list jumps there), side questions
  (`threads.sideQuestion`, answered beside the conversation without interrupting a turn), forking the
  whole conversation, the parent conversation and the sub-conversations (`threads.list` with
  `parentId`, a page at a time). Typing `@` in the composer offers the agent's own entries
  (`agents.mentions`) and project files (`fs.find`, one search at a time); a file goes along as a
  `file` block. The "+" menu also lists the agent's slash commands (`commands`); picking one puts
  `/name` at the start of the draft, in place of a command already typed there, and sends nothing.
  A failed turn is acknowledged (`threads.acknowledgeFailure`) once the chat screen
  shows it in the foreground, not while another screen or a picture covers the conversation.
  Disconnecting settles edits still waiting for an answer as unknown: their text goes back into
  the draft, and nothing is resent. Like a receipt, the message an edit or a take-back returns is
  saved to storage before the request leaves (`returning` in the drafts file); if that write fails
  the request is not sent and the message stays where it is. After a restart that lost the answer,
  the saved message goes back into its draft once, with a note to check the conversation. A
  drafts file or picture that exists but cannot be read is never taken for an empty set: nothing
  on disk is written over or cleaned up, and the host's composers take no input and send or take
  back nothing until a later save reads it in full. A file that is not JSON is kept aside with its
  pictures under a name of its own. A send or a start takes the draft as the composer showed it: a
  draft that changed meanwhile, for example when a message came back into it, is shown first.
- **Model, effort and other options.** The composer shows the model with its reasoning effort,
  and the access mode, found by the category the agent reports (`model`, `thought_level`, `mode`),
  on one row with "+" and the send button; on a narrow row the access mode's label gives way
  first, down to its shield. The model sheet lists the first four models (the chosen one always
  among them) with "More models", the effort levels as one row of segments with the agent's
  default first, other short options (up to four choices, none relaxing safeguards) as segments
  too, and every other option as a row that opens its values; a last line says what the chosen
  model is, that a change during a turn may apply from the next one, or that the computer is
  offline. An option's values list the choices that relax safeguards last, in red. Changing the
  effort keeps the sheet open. Labels are the agent's own; an ID-like level (`low`) only gains a
  capital. The agents of a new conversation say when their tightest plan limit is at 90% or
  used up.
- **Composer tray.** Under the composer, like Kettu's, the tray shows the computer with its
  connection and, through a relay, the round trip to it (how long `app.hello` and then each
  `app.ping` heartbeat took to be answered; no request is added for it), the project, the agent's tightest plan limit (`rateLimits`, as a ring) and how full
  the context is (`usage`, as a pie); while the computer is not reachable it says so instead. The
  row folds away while the soft keyboard is up.
- **Approvals and options.** Only a request still pending in the open thread can be answered, and
  only with its own option or question IDs. Each button carries the request and option it showed
  when drawn, and answers wait while the thread reloads. A choice the agent marks as relaxing
  safeguards needs a confirmation and reads red. The composer keeps the last confirmed value
  while a change is pending. Host updates take precedence over older replies. Every option, choice and agent stays reachable: past the buttons' room a sheet
  lists them all.
- **Conversation layout.** Consecutive reasoning and tool steps fold into one line that says what
  they did ("Thought · read 3 files · ran 2 commands") or what runs now, and expands into one line
  per step; each step expands into its output. The phone's Markdown view draws no tables and no
  images, so agent Markdown is reshaped first: a table becomes a list with one item per row, an
  image becomes a marker, headings below `##` read as `##`, and task boxes become ✓ and ○. Code and
  tool output use a monospace font with the Chinese fallback. Long messages are split into
  separate rows so only visible parts need layout. When earlier history arrives, the list
  anchors the viewport to the item and part that were visible.
- **Pictures.** Images carried inline (user messages, tool results, Markdown `data:` links) show
  as thumbnails and open full screen on tap. A worker decodes JPEG and PNG locally and fetches
  nothing; an image the host only names by address shows a marker.
- **Start screen.** The app reconnects to the most recently used computer. A static night sky
  frames the computer list, pairing controls and up to three recent conversations. A tap on a
  conversation opens it directly. A tap on the computer opens active and recent conversations
  across projects, with a link to the complete list.
- **Navigation.** The bottom bar switches between Chats, Projects, Archive and Usage. The top
  bar switches computers, opens Settings, searches or starts a conversation in the last active
  project. The new conversation form can change the folder. Back returns to Chats first and
  then to the computers. Git details stay in project tools.
- **Project pages.** The Projects tab shows the projects' title with a
  chip for their order (recent activity or name), then a project tree built from the newest 100
  conversations across projects (`threads.list` without a project), kept current by list
  events; while the computer cannot be reached a line above it says why. A project folds
  open on at most five conversations, waiting and running ones first, with "New session" and
  "Open project" (or "All N") under them. A project page groups its conversations as pinned,
  today, yesterday, earlier this week and by month, under a floating "New session" bar. Days use
  the phone’s current UTC offset. Weeks start on Monday. Rows say "Waiting", show the running
  mark, say "Failed", or give a short time.
- **Files.** Browsing, file previews and single-file Git diffs are read-only and limited by the
  host to known project roots. An image file, also from the change list, previews as the picture.
  Attaching a file inserts `@path` and a `file` block; the agent reads it on the host. Detaching
  removes a mention that attaching added, never one the user typed. The phone uploads no files.
- **Phone images.** For agents that accept images (`imageInput`), the composer offers the system
  image picker. The picked image is scaled to at most 1568 px on its long side, encoded as JPEG
  and sent inline as an `image` block, up to four per message. The draft keeps it until sent.
- **Search.** The home and a project's page open search (`search.threads`, `interactive`): the
  host searches titles and messages a quarter second after typing stops, each request supersedes
  the previous one, and leaving cancels it there. A hit shows the matching words in context. A
  search opened on a project's page asks for more hits and keeps that project's, until widened.
- **Managing conversations.** A long press on a conversation (home tree, project page, search,
  archived list) opens its menu: pin, rename, mark a failure as viewed, archive or restore
  (`threads.update`), and delete after a confirmation (`threads.setDeleted`, never `purge`).
  Nothing changes on the phone before the host confirms; a second change to the same
  conversation waits for the first answer. Archived conversations, of all projects or one, list
  newest first from `threads.list` with `includeArchived`, reading a few pages on their own
  until a screenful is found. Rows say "Failed" only for a failure nobody has viewed yet
  (`unseenFailureId`), like the desktop's sidebar; a folded project counts them.
- **Managing projects.** A long press on a project of the home, or the menu of its page, renames,
  pins, hides or shows it again (`projects.update`), archives its idle conversations
  (`projects.archiveThreads`, after a confirmation) and opens its files, Git history and archived
  conversations. Hidden projects are listed in Settings to show them again.
- **New conversation page.** Laid out like Kettu's start page: a line of the day, the newest
  conversations to continue (a tap opens one), the project card with its folder and, in a
  repository, its branch and number of uncommitted files (`workspace.gitStatus`, asked for when
  the form opens), and the agents as tiles with their plan, the chosen one outlined in blue. The
  tiles keep the list's order, so a tap never moves one: the first four installed agents, the
  last of them giving way to a chosen agent from further down; one agent alone spans the row,
  and past four "All" opens the full list. Names, paths and branches are shortened to the
  phone's width. Workflows and artifacts are Kettu's own and stay out. The composer below
  starts the conversation.
- **Folders for a new conversation.** The new-conversation form opens a folder picker
  (`fs.list`) at its project: subfolders, the repository's worktrees (`workspace.worktrees`) and
  the other projects. A paired phone stays inside known projects; the draft belongs to the folder.
  A worktree opens like a folder, so the host checks it before it can be chosen; one outside the
  computer's projects, such as a worktree beside the repository, must be added as a project on the
  computer first.
- **Git history.** From a project's menu or its files: commits of HEAD or of every branch and
  tag in pages (`workspace.gitLog`, starting over when the snapshot moves), local branches
  (`workspace.gitBranches`), a commit with its message and files (`workspace.gitCommit`) and one
  file's changes in it (`workspace.gitCommitDiff`). A text file's preview shows which commit
  last changed each of its first 2000 lines (`workspace.gitBlame`). Long lines are cut into
  parts, as in messages.
- **Settings.** Grouped like Kettu's settings: the computer with its connection, its round trip
  (as Kettu's tag, green below 80 ms) and Arco version, and adding another; what the computer keeps for this phone (its usage, archived
  conversations, hidden projects to show again); this phone's pairing and revoking it; the interface language;
  how the phone reaches the computer (relay or direct, with the address); and the versions in
  use. The interface language (system, Chinese or English) applies at once and is kept in
  `prefs.json` in the data directory. The phone's own pairing comes from `remote.status`; a
  paired device sees and revokes only itself. The computer's own settings stay on the computer:
  `settings.update` and `remote.set` are refused to a paired device.
- **Usage.** Laid out like Kettu's usage page: a greeting with the fullest window, then a card
  per installed agent with its plan, its sign-in and each rate limit window (the share used as a
  bar, amber from 70 % and red from 90 %, when it resets in relative and local time, and the
  agent's note), when the readings were taken and where they came from: the agent itself, a
  gateway that shows only the local account, or the core's external feed. The data is
  `agents.list`, kept current by the host's agent events; Refresh at the top right asks for
  `agents.refresh`, the desktop's "Detect again". Offline, the page says so and keeps what was
  read before. The conversation menu's "Usage" shows the open conversation's context, its
  tokens in total and in the last turn, its output speed, and its agent's limits, the live copy
  in the conversation while the agent's own reading is in use. The page is
  `WorkAction::OpenUsage`; the conversation's is `WorkAction::OpenThreadUsage`.

## Pinned upstream

| Component | Version |
| --- | --- |
| Makepad | `wyeworks/makepad` at `1aa19396cc42763865deecbe8b5de2b5ddabc67a`, the revision Moly v0.2.4 ships on Android and iOS; its `draw` and `code_editor` crates from `third_party` |
| Moly Kit (adapted source) | `moly-ai/moly-ai` v0.2.4, commit `33b09e82` |
| cargo-makepad | the same Makepad revision |

Moly Kit is not a Cargo dependency. Its chat, message list, prompt input and Markdown widgets
were copied into `app/src/kit` and adapted, which leaves out AITK, MCP, realtime and model clients.

## Test

Run from the repository root with PowerShell 7 on Windows or a POSIX shell elsewhere. The first
build fetches the Arco crates named in `Cargo.toml` from GitHub.

```text
cargo test --locked -p arco-mobile-core
cargo test --locked -p arco-mobile
```

The real-core tests drive the production pairing, transport and session against the `websocket`
test binary of `arco-core`, which serves the real HTTP and WebSocket endpoints with a fake agent.
No agent CLI runs and no quota is used.

```text
# in an Arco checkout at the revision in Cargo.toml
# (prepare the CPUI SDK first: node apps/windows-cpui/prepare-sdk.mjs)
cargo test --locked -p arco-core --test websocket --no-run
# here, with the printed path of the websocket test binary
ARCO_CORE_FIXTURE=<path> cargo test --locked -p arco-mobile-core --test real_core -- --ignored --test-threads=1
```

They cover pairing over LAN HTTP and over HTTPS through a TLS proxy with a test CA (the Mozilla
roots must refuse it), history paging to the first item with a constant `snapshotSeq`, workspace
listing, Git status, a diff and a refused path, a new conversation with streaming and approval,
a model change, active conversations, queue cancellation, promoting a queued message, steering
and stopping a desktop turn, receipt recovery without resending, the refusal of a desktop-only method
for a paired device, and revocation. A second test searches, renames, pins, archives, restores and
deletes a conversation, renames, pins, hides and shows a project and archives its idle conversations,
browses folders and worktrees (and is refused above a project's root, and in a worktree beside the
repository until the computer adds it as a project), reads the Git history, a
commit, its diff and blame, shows this phone's pairing, reads a conversation's last turn tokens
and detects the agents again with their rate limits, and checks that adding and removing
projects, creating worktrees and the conversation ledger (`conversations.usage`) are refused to a
paired device. A third test covers the
conversation operations: a side question, find, `@` suggestions, taking a queued message back into
the composer, sub-conversations, acknowledging a failure, the host refusing a history edit while
the agent's background work runs, and the phone refusing what the agent does not offer.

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

See the [Android build guide](android/README.md) for the isolated build, the minimal-permission
manifest, license notices, test signing, the API 30 import check and emulator checks.

## Build for iOS

See the [iOS build and verification guide](ios/README.md) for the simulator-first build of the same
Rust executable, application bundle resources, license notices and outstanding runtime checks.

## Platform ownership

| Area | Files | Change by |
| --- | --- | --- |
| Shared protocol and state | `core/**` | Both platforms; keep `cargo test -p arco-mobile-core` green |
| Shared screens and widgets | `app/src/app.rs`, `state.rs`, `render.rs`, `style.rs`, `screens/**`, `kit/**` | Both platforms; agree on changes |
| Android bridge | `app/src/secrets.rs` (`mod android`), `app/src/platform.rs` (`mod android`), files under `android/` (manifest, packaging patch) | Android |
| iOS bridge | `app/src/secrets.rs` (`mod apple`), `app/src/platform.rs` (`mod ios`), files under `ios/` (Info.plist entries, icons, packaging) | iOS |

## Not in this version

- Taking a new photo for a message; the picker offers the photos already on the phone.
- A dark theme; the interface follows Kettu's light style.
- Rare characters on phones. To keep the package small, phones carry the common Chinese
  characters (GB2312 and Big5 level 1), kana, punctuation and symbols, and about 330 common
  emoji (`fonts.py`). Other characters and emoji have no glyph there. Desktop uses the same Chinese subsets
  and the full emoji font.
- Revoking this phone from the phone while a relay pairing still waits for the computer; remove it
  on the computer instead.
- Side chats (`threads.sideChat` serves only the desktop's own connection; side questions
  work). Back from a fork or a sub-conversation returns to the list, not to the conversation it
  came from.
- Spend over time and a conversation's budgets: the host answers `conversations.usage`, its
  ledger of metered and estimated spend, only on the desktop, and the protocol carries no usage
  history. Kettu's "used / left" switch would need a new saved preference.
- Adding or removing projects, creating worktrees and committing: the host refuses
  `projects.add`, `projects.remove` and `workspace.createWorktree` to a paired device, and the
  protocol has no method that commits (`workspace.gitCommit` reads one commit).
- A text size setting: Makepad 1aa19396 scales text per widget only (`DrawText::font_scale`), and
  a window's `dpi_override` scales the whole interface, read on Android only when the surface
  changes and not at all on iOS.
- Pictures the host only names by path or address in a message, and GIF or WebP pictures, which
  show as markers.
- Long press is the phone's way to choose between steering and queueing; desktop builds only
  show the default.
