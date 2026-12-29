//! Walks a debug build of the desktop through its screens, see [`crate::demo`].

use arco_mobile_core::{
    proto::rpc::UsageReading,
    session::{Attempt, Target},
    usage::Period,
};

use super::*;
use crate::{
    demo,
    kit::swipe_row::SwipeRowWidgetRefExt,
    prefs::{Appearance, Language, Pref},
    screens::{
        chat_actions::{ChatAction, ChatSheet},
        usage_tokens::By,
    },
    state::Screen,
};

impl App {
    /// Shows the demo's computers instead of the paired ones, connected to the first.
    pub(super) fn start_demo(&mut self, cx: &mut Cx) {
        // On the desktop close to a phone's density, as far as the monitor has room for it.
        if !cfg!(any(target_os = "android", target_os = "ios")) {
            cx.windows[CxWindowPool::id_zero()].dpi_override = Some(1.5);
        }
        self.state.hosts = demo::hosts();
        let record = self.state.hosts[0].clone();
        let mut session = Session::new(&record.device_id);
        session.on_net(demo::ready());
        session.on_net(NetEvent::Latency {
            round_trip: std::time::Duration::from_millis(24),
        });
        self.state.active = Some(Active { record, session });
        self.state.reset_to(Screen::Hosts);
        if let Some(runtime) = self.runtime.as_mut() {
            // Else the app would take the name and the list from its own records.
            runtime.labeled = true;
        }
        self.demo_timer = cx.start_interval(0.12);
    }

    /// Answers what the session asked, and what it asks because of the answers.
    pub(super) fn answer_demo(&mut self) {
        while let Some(session) = self.state.session_mut() {
            let requests = session.take_outbox();
            if requests.is_empty() {
                break;
            }
            for request in &requests {
                session.on_net(demo::answer(request));
            }
        }
    }

    /// Runs the commands of `scene.txt` once it changed.
    pub(super) fn poll_demo(&mut self, cx: &mut Cx) {
        let Some(path) = self
            .runtime
            .as_ref()
            .map(|runtime| runtime.data_dir.join("scene.txt"))
        else {
            return;
        };
        let Ok(scene) = fs::read_to_string(&path) else {
            return;
        };
        if self.demo_scene == scene {
            // The scene was drawn since the last tick: say so to the script.
            let _ = fs::write(path.with_extension("done"), &scene);
            return;
        }
        self.demo_scene.clone_from(&scene);
        for command in scene
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
        {
            self.demo_command(cx, command);
            self.refresh(cx);
        }
    }

    /// One command of a scene: a page, a sheet, or how the app looks.
    fn demo_command(&mut self, cx: &mut Cx, command: &str) {
        let (name, rest) = command.split_once(' ').unwrap_or((command, ""));
        let work = |action| AppAction::Work(action);
        let tab = |app: &mut Self, cx: &mut Cx, tab: Tab| {
            app.state.reset_to(Screen::Hosts);
            app.state.show(tab.screen());
            app.dispatch(cx, AppAction::Tab(tab));
        };
        let picker = |picker| AppAction::OpenPicker(picker);
        let action = match name {
            "dark" => AppAction::Set(Pref::Appearance(Appearance::Dark)),
            "light" => AppAction::Set(Pref::Appearance(Appearance::Light)),
            "en" => AppAction::Set(Pref::Language(Language::English)),
            "zh" => AppAction::Set(Pref::Language(Language::Chinese)),
            "text-size" => AppAction::Set(Pref::TextSize(rest.parse().unwrap_or(2))),
            "hosts" => {
                self.state.reset_to(Screen::Hosts);
                return;
            }
            "empty" => {
                self.state.hosts.clear();
                return;
            }
            "chats" => return tab(self, cx, Tab::Sessions),
            "projects" => return tab(self, cx, Tab::Projects),
            "workflows" => return tab(self, cx, Tab::Workflows),
            "workflow" => work(WorkAction::OpenWorkflow(rest.to_owned())),
            "new-workflow" => work(WorkAction::NewWorkflow),
            "send-back" => work(WorkAction::AskSendBack {
                run_id: "wf1".into(),
                step_id: "accept".into(),
            }),
            "filter" => work(WorkAction::FilterChats(
                crate::workbench::ChatFilter::Waiting,
            )),
            "changes" => work(WorkAction::OpenChanges),
            "archived" => work(WorkAction::OpenArchived(None)),
            // The row a page's list starts at: "scroll usage 6".
            "scroll" => {
                let (screen, row) = rest.split_once(' ').unwrap_or((rest, "0"));
                let list = [live_id!(screens), LiveId::from_str(screen), live_id!(list)];
                self.ui
                    .portal_list(&list)
                    .set_first_id_and_scroll(row.parse().unwrap_or(0), 0.0);
                self.ui.redraw(cx);
                return;
            }
            // Moves the first rows of a list aside, after they were drawn once.
            "swipe" => {
                let list = [live_id!(screens), LiveId::from_str(rest), live_id!(list)];
                let list = self.ui.portal_list(&list);
                for row in 0..12 {
                    if let Some((_, item)) = list.get_item(row) {
                        item.as_swipe_row().uncover(cx);
                    }
                }
                self.ui.redraw(cx);
                return;
            }
            "usage" => return tab(self, cx, Tab::Usage),
            "usage-period" => work(WorkAction::UsagePeriod(
                Period::ALL[rest.parse().unwrap_or(0) % 4],
            )),
            "usage-by" => work(WorkAction::UsageBy(By::ALL[rest.parse().unwrap_or(0) % 3])),
            "usage-left" => AppAction::Set(Pref::LimitsLeft(rest != "no")),
            // A computer that still counts, or that cannot.
            "usage-reading" | "usage-old" => {
                if let Some(session) = self.state.session_mut() {
                    session.usage.unsupported = name == "usage-old";
                    session.usage.reading = (name == "usage-reading").then_some(UsageReading {
                        done: 423,
                        total: 1569,
                    });
                }
                self.state.revision += 1;
                return;
            }
            "settings" => work(WorkAction::OpenSettings),
            "search" => work(WorkAction::OpenSearch(None)),
            "find" => work(WorkAction::Search(rest.to_owned())),
            "new" => AppAction::NewSession,
            "chat" => AppAction::OpenThread(rest.to_owned()),
            "threads" => AppAction::OpenProject((!rest.is_empty()).then(|| rest.to_owned())),
            "files" => work(WorkAction::OpenFiles("C:/work/arco-app".into())),
            "preview" => AppAction::PreviewFile("app/src/style.rs".into()),
            "diff" => AppAction::PreviewDiff("app/src/style.rs".into()),
            "gitlog" => work(WorkAction::OpenGit("C:/work/arco-app".into())),
            "commit" => work(WorkAction::OpenCommit("be3b80712cd0".into())),
            "folders" => work(WorkAction::OpenFolders("C:/work/arco-app".into())),
            "add-project" => work(WorkAction::ChooseProject),
            "select" => work(if self.state.work.selection.is_some() {
                WorkAction::ToggleSelected(rest.to_owned())
            } else {
                WorkAction::Select(rest.to_owned())
            }),
            "select-delete" => work(WorkAction::ActOnSelected(crate::workbench::Bulk::Delete)),
            "new-folder" => work(WorkAction::AskNewProject("C:/work".into())),
            "thread-usage" => work(WorkAction::OpenThreadUsage),
            "pair" => AppAction::AddHost,
            "model" => picker(Picker::Model { new_thread: false }),
            "attach" => picker(Picker::Attach { new_thread: false }),
            "mode" => picker(Picker::Values {
                new_thread: false,
                option_id: "mode".into(),
            }),
            "send-mode" => picker(Picker::SendMode),
            "agents" => picker(Picker::Agents),
            "chat-menu" => picker(Picker::Chat(ChatSheet::Menu)),
            "prompts" => picker(Picker::Chat(ChatSheet::Prompts)),
            "side" => {
                self.dispatch(cx, AppAction::Chat(ChatAction::OpenSide));
                if rest.is_empty() {
                    return;
                }
                AppAction::Chat(ChatAction::AskSide(rest.to_owned()))
            }
            "item-menu" => picker(Picker::Chat(ChatSheet::Item(rest.to_owned()))),
            "file-menu" => work(WorkAction::FileMenu {
                cwd: "C:/work/arco-app".into(),
                path: "app/src/style.rs".into(),
            }),
            "take" => AppAction::TakeFile {
                cwd: "C:/work/arco-app".into(),
                path: "target/build.log".into(),
                how: crate::services::Take::Save,
            },
            "share-in" => {
                self.on_shared(crate::services::Shared {
                    text: rest.to_owned(),
                    ..Default::default()
                });
                self.open_wanted(cx);
                return;
            }
            // The composer of the page: "write 2 Text" attaches two pictures under the text.
            "write" => return self.demo_draft(rest, None),
            // The message sent last, in one of its states: "outgoing unknown 1 Text".
            "outgoing" => {
                let (state, message) = rest.split_once(' ').unwrap_or((rest, "0"));
                let delivery = match state {
                    "sending" => Delivery::Sending,
                    "checking" => Delivery::Checking,
                    "unknown" => Delivery::Unknown,
                    _ => Delivery::NotSent,
                };
                return self.demo_draft(message, Some(delivery));
            }
            "thread-menu" => work(WorkAction::ThreadMenu(rest.to_owned())),
            "project-menu" => work(WorkAction::ProjectMenu("C:/work/arco-app".into())),
            "rename" => work(WorkAction::RenameThread("claude:layout".into())),
            "delete" => work(WorkAction::AskDelete("claude:reconnect".into())),
            "toast" => {
                self.state.toast(rest, false);
                return;
            }
            "close" => {
                self.dispatch(cx, AppAction::Cancelled);
                work(WorkAction::CloseOverlay)
            }
            _ => {
                eprintln!("demo: no command {command}");
                return;
            }
        };
        self.dispatch(cx, action);
    }

    /// Fills the draft of the page from `message`, the number of its pictures and its text, or with
    /// `delivery` the message sent from there last.
    fn demo_draft(&mut self, message: &str, delivery: Option<Delivery>) {
        let (count, text) = message.split_once(' ').unwrap_or((message, ""));
        let Some(key) = self.draft_key() else {
            return;
        };
        let Some(session) = self.state.session_mut() else {
            return;
        };
        let picture = include_bytes!("../../resources/arco.png");
        let mut written = Session::new("demo");
        written.set_draft_text(&key, text);
        for _ in 0..count.parse().unwrap_or(0) {
            let _ = written.attach_image(&key, "image/png", picture);
        }
        if text.contains("@README.md") {
            written.attach_file(&key, "README.md");
        }
        let written = written.draft(&key).cloned().unwrap_or_default();
        let mut draft = session.draft(&key).cloned().unwrap_or_default();
        match delivery {
            None => {
                draft.text = written.text;
                draft.files = written.files;
                draft.images = written.images;
            }
            Some(delivery) => {
                draft.attempt = Some(Attempt {
                    client_message_id: message.to_owned(),
                    text: written.text,
                    files: Vec::new(),
                    inserted: Vec::new(),
                    images: written.images,
                    target: Target::Send {
                        thread_id: key.clone(),
                    },
                    delivery,
                });
            }
        }
        session.import_drafts([(key, draft)].into());
    }
}
