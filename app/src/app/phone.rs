//! What the app does with the phone itself: feedback under the finger, the lock in front of the
//! app, and staying connected in the background to tell what happens there.

use super::*;
use crate::{
    notices::{self, Watch},
    services::{self, Feel, NoticeAccess, Unlock},
};

/// How long the background waits for a computer that does not answer.
const LOST_FOR: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// What the phone was asked its screen lock for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unlocking {
    /// To show the app again.
    Open,
    /// To turn the app lock on: it proves that the lock can be opened.
    TurnOn,
}

/// The app is in the background and stays connected.
pub(super) struct Background {
    watch: Watch,
    /// What the quiet notification counts, once it shows.
    going_on: usize,
    /// Since when the computer has not answered.
    lost: Option<Instant>,
}

impl App {
    /// Applies the choices about the phone at startup.
    pub(super) fn start_phone(&mut self, cx: &mut Cx) {
        let prefs = self.state.work.prefs;
        services::set_haptics(prefs.haptics);
        if prefs.lock && services::offered().lock {
            services::hide_in_recents(true);
            self.lock(cx);
            self.ask_unlock();
        }
    }

    // --- feedback ---------------------------------------------------------------------------------

    pub(super) fn feel(&self, action: &AppAction) {
        if self.state.work.prefs.haptics
            && let Some(kind) = feel_of(action)
        {
            services::feel(kind);
        }
    }

    // --- choices that need the phone's consent ----------------------------------------------------

    /// Whether a choice applies now. One that needs the phone's consent asks for it, and applies
    /// once it is given.
    pub(super) fn consents(&mut self, change: Pref) -> bool {
        match change {
            Pref::Notify(true) if services::notice_access() != NoticeAccess::Allowed => {
                self.wants_notices = true;
                services::ask_notices();
                false
            }
            Pref::Lock(true) if !services::can_unlock() => {
                self.state.toast(no_screen_lock(), true);
                false
            }
            Pref::Lock(true) => {
                self.unlocking = Some(Unlocking::TurnOn);
                services::unlock(tr!("打开应用锁", "Turn on the app lock"));
                false
            }
            _ => true,
        }
    }

    /// Makes a choice about the phone, consented to, and what follows from it.
    pub(super) fn choose(&mut self, change: Pref) {
        let data_dir = self
            .runtime
            .as_ref()
            .map(|runtime| runtime.data_dir.clone());
        crate::prefs::set(&mut self.state, change, data_dir.as_deref());
        match change {
            Pref::Haptics(on) => services::set_haptics(on),
            Pref::Lock(on) => services::hide_in_recents(on),
            _ => {}
        }
    }

    // --- the app lock -----------------------------------------------------------------------------

    fn lock(&mut self, cx: &mut Cx) {
        self.state.locked = true;
        self.state.revision += 1;
        // A field under the cover would still take what the keyboard types.
        cx.set_key_focus(Area::Empty);
    }

    pub(super) fn ask_unlock(&mut self) {
        self.asks_unlock = false;
        self.unlocking = Some(Unlocking::Open);
        services::unlock(tr!("解锁 Arco", "Unlock Arco"));
    }

    /// The phone's answer to a question for its screen lock.
    pub(super) fn on_unlock(&mut self, answer: Unlock) {
        match (self.unlocking.take(), answer) {
            (Some(Unlocking::TurnOn), Unlock::Yes) => self.choose(Pref::Lock(true)),
            (Some(Unlocking::TurnOn), Unlock::NothingToAsk) => {
                self.state.toast(no_screen_lock(), true)
            }
            (Some(Unlocking::Open), Unlock::Yes) => self.state.locked = false,
            // Without a screen lock nothing could open the app again.
            (Some(Unlocking::Open), Unlock::NothingToAsk) => {
                self.state.locked = false;
                self.choose(Pref::Lock(false));
                self.state.toast(
                    tr!(
                        "手机已没有锁屏密码，应用锁已关闭。",
                        "The phone has no screen lock any more, so the app lock is off."
                    ),
                    true,
                );
            }
            (_, Unlock::No) | (None, _) => {}
        }
        self.state.revision += 1;
    }

    // --- leaving the screen and coming back -------------------------------------------------------

    /// Another app is on the screen now.
    pub(super) fn left_screen(&mut self, cx: &mut Cx) {
        // Not while the phone asks for its screen lock over the app, nor for a picture chosen for
        // a message.
        let own = self.unlocking.is_some() || self.state.image_for.is_some();
        if self.state.work.prefs.lock && services::offered().lock && !own {
            self.lock(cx);
            self.asks_unlock = true;
            self.refresh(cx);
        }
        if self.state.work.prefs.notify
            && services::offered().notices
            && let Some(session) = self.state.session()
        {
            self.background = Some(Background {
                watch: Watch::new(session),
                going_on: 0,
                lost: None,
            });
            self.keep_watch();
        }
    }

    pub(super) fn came_back(&mut self) {
        if self.background.take().is_some() {
            services::watch(None);
            services::forget_notices();
        }
    }

    /// The app takes input again, also after a question of the phone's over it.
    pub(super) fn resumed(&mut self, cx: &mut Cx) {
        if self.state.locked && self.asks_unlock {
            self.ask_unlock();
        }
        if std::mem::take(&mut self.wants_notices) {
            if services::notice_access() == NoticeAccess::Allowed {
                self.choose(Pref::Notify(true));
            } else {
                self.state.toast(
                    tr!(
                        "没有通知权限。可以在系统设置里为 Arco Mobile 打开通知。",
                        "Notifications are off for Arco Mobile. Turn them on in the system settings."
                    ),
                    true,
                );
            }
            self.refresh(cx);
        }
    }

    /// In the background: tells what changed, and stays connected as long as something goes on.
    pub(super) fn keep_watch(&mut self) {
        let (Some(background), Some(active)) =
            (self.background.as_mut(), self.state.active.as_ref())
        else {
            return;
        };
        for notice in background.watch.update(&active.session) {
            services::tell(&notice, &active.record.id);
        }
        background.lost = match active.session.link() {
            Link::Ready => None,
            _ => background.lost.or_else(|| Some(Instant::now())),
        };
        let lost = background
            .lost
            .is_some_and(|since| since.elapsed() > LOST_FOR);
        let going_on = if lost {
            0
        } else {
            notices::going_on(&active.session)
        };
        if going_on == background.going_on {
            return;
        }
        background.going_on = going_on;
        let title = trf!("{going_on} 个会话正在进行", "{going_on} in progress");
        services::watch((going_on > 0).then_some(title.as_str()));
    }

    // --- notifications the user opened ------------------------------------------------------------

    /// Opens the conversation or the workflow of a notification, once its computer is connected.
    pub(super) fn open_noticed(&mut self, cx: &mut Cx) {
        let Some((host, thread)) = self.noticed.clone() else {
            return;
        };
        if self
            .state
            .active
            .as_ref()
            .is_none_or(|active| active.record.id != host)
        {
            self.noticed = None;
            if self.state.hosts.iter().any(|known| known.id == host) {
                self.connect(&host);
                self.noticed = Some((host, thread));
            }
            return;
        }
        if self.state.is_ready() {
            self.noticed = None;
            self.dispatch(cx, AppAction::Cancelled);
            self.state.reset_to(Screen::Hosts);
            self.state.show(Tab::Sessions.screen());
            match thread.strip_prefix("workflow:") {
                Some(run) => {
                    self.open_tab(Tab::Workflows);
                    self.dispatch(
                        cx,
                        AppAction::Work(WorkAction::OpenWorkflow(run.to_owned())),
                    );
                }
                None => self.dispatch(cx, AppAction::OpenThread(thread)),
            }
            // This runs after the shell was brought up to date, and a connection that died
            // while the phone froze the app brings no answer that would do it again.
            self.refresh(cx);
        }
    }
}

fn no_screen_lock() -> &'static str {
    tr!(
        "请先在系统设置里设置锁屏密码、指纹或面容。",
        "Set up a screen lock, fingerprint or face in the system settings first."
    )
}

/// The feedback an action gives. Opening pages and menus gives none: a long press is answered by
/// Android itself.
fn feel_of(action: &AppAction) -> Option<Feel> {
    use crate::workbench::WorkAction as Work;
    match action {
        AppAction::Tab(_)
        | AppAction::ToggleChoice { .. }
        | AppAction::PickOption { .. }
        | AppAction::ChooseAgent(_)
        | AppAction::ToggleProject(_)
        | AppAction::Set(_)
        | AppAction::Work(Work::FilterChats(_) | Work::GitTab(_) | Work::ChooseTemplate(_)) => {
            Some(Feel::Tick)
        }
        AppAction::Send(_)
        | AppAction::StartThread
        | AppAction::Stop
        | AppAction::Respond { .. }
        | AppAction::SubmitQuestions
        | AppAction::SteerQueued(_)
        | AppAction::CancelQueued(_)
        | AppAction::Confirmed
        | AppAction::CopyText(_)
        | AppAction::Work(
            Work::ActOnStep { .. } | Work::StartWorkflow | Work::Pin { .. } | Work::Archive { .. },
        ) => Some(Feel::Tap),
        _ => None,
    }
}
