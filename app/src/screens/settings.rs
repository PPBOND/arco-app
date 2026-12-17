//! Settings, like the parts of Kettu's settings a paired phone can use: the interface language,
//! this phone's pairing on the connected computer, archived conversations and hidden projects,
//! and the versions in use.

use arco_mobile_core::{proto::PROTOCOL_VERSION, tr, trf};
use makepad_widgets::*;

use crate::{
    state::{AppAction, AppState},
    style::{self, set_label},
    text,
    workbench::{Language, WorkAction},
};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    // One choice of a row of choices: outlined, or tinted blue once chosen.
    ChoiceChip = <Button> {
        width: Fill, height: 40
        padding: {left: 8, right: 8, top: 0, bottom: 0}
        margin: 0
        align: {x: 0.5, y: 0.5}
        draw_text: {
            color: (ARCO_TEXT)
            color_hover: (ARCO_TEXT)
            color_down: (ARCO_TEXT)
            color_focus: (ARCO_TEXT)
            color_disabled: (ARCO_FAINT)
            text_style: <THEME_FONT_REGULAR> { font_size: 10.0 }
        }
        draw_bg: {
            instance chosen: 0.0
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(1.0, 1.0, self.rect_size.x - 2.0, self.rect_size.y - 2.0, 6.0);
                sdf.fill_keep(mix(mix(#FFFFFF, #F0F0F1, self.down), #E8F0FC, self.chosen));
                sdf.stroke(mix(#E2E2E4, #x0060E2, self.chosen), 1.0);
                return sdf.result;
            }
        }
    }

    HiddenRow = <View> {
        visible: false
        width: Fill, height: Fit
        spacing: 8
        align: {y: 0.5}
        name = <Label> {
            width: Fill
            padding: 0
            flow: Right, draw_text: { color: (ARCO_TEXT), text_style: <THEME_FONT_REGULAR> { font_size: 10.5 } }
        }
        show = <MiniButton> {}
    }

    pub SettingsScreen = {{SettingsScreen}} {
        width: Fill, height: Fill
        flow: Down
        <ScrollYView> {
            width: Fill, height: Fill
            flow: Down, spacing: 6
            padding: {left: 14, right: 14, top: 4, bottom: 24}
            language_title = <SectionTitle> { padding: {left: 8, right: 8, top: 8, bottom: 4} }
            <Card> {
                languages = <View> {
                    width: Fill, height: Fit
                    spacing: 8
                    system = <ChoiceChip> {}
                    chinese = <ChoiceChip> {}
                    english = <ChoiceChip> {}
                }
                language_note = <MutedText> { width: Fill }
            }
            device_title = <SectionTitle> { padding: {left: 8, right: 8, top: 14, bottom: 4} }
            <Card> {
                device_name = <StrongText> { width: Fill, flow: Right }
                device_detail = <MutedText> { width: Fill }
                device_note = <MutedText> { width: Fill }
                revoke = <DangerButton> { width: Fill }
            }
            conversations_title = <SectionTitle> { padding: {left: 8, right: 8, top: 14, bottom: 4} }
            <Card> {
                archived = <View> {
                    width: Fill, height: Fit
                    spacing: 8
                    align: {y: 0.5}
                    cursor: Hand
                    <Icon> {
                        icon_walk: { width: 16, height: 16 }
                        draw_icon: { svg_file: dep("crate://self/resources/icons/archive.svg"), color: (ARCO_MUTED) }
                    }
                    archived_label = <ArcoText> { width: Fill }
                    <Icon> {
                        icon_walk: { width: 10, height: 10 }
                        draw_icon: { svg_file: dep("crate://self/resources/icons/next.svg"), color: (ARCO_FAINT) }
                    }
                }
                hidden_box = <View> {
                    width: Fill, height: Fit
                    flow: Down, spacing: 6
                    hidden_title = <MutedText> { width: Fill, margin: {top: 6} }
                    h0 = <HiddenRow> {}
                    h1 = <HiddenRow> {}
                    h2 = <HiddenRow> {}
                    h3 = <HiddenRow> {}
                    h4 = <HiddenRow> {}
                    h5 = <HiddenRow> {}
                    hidden_more_box = <View> {
                        width: Fill, height: Fit
                        hidden_more = <MutedText> { width: Fill }
                    }
                }
            }
            about_title = <SectionTitle> { padding: {left: 8, right: 8, top: 14, bottom: 4} }
            <Card> {
                app_version = <ArcoText> { width: Fill }
                host_version = <MutedText> { width: Fill }
            }
        }
    }
}

const HIDDEN_SLOTS: usize = 6;
const HIDDEN_IDS: [&[LiveId]; HIDDEN_SLOTS] =
    [ids!(h0), ids!(h1), ids!(h2), ids!(h3), ids!(h4), ids!(h5)];

#[derive(Live, LiveHook, Widget)]
pub struct SettingsScreen {
    #[deref]
    view: View,
    /// The hidden project each slot showed when it was drawn.
    #[rust]
    hidden: Vec<String>,
}

impl Widget for SettingsScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let mut intents = Vec::new();
        for (id, language) in [
            (ids!(system), Language::System),
            (ids!(chinese), Language::Chinese),
            (ids!(english), Language::English),
        ] {
            if self.button(id).clicked(actions) {
                intents.push(AppAction::Work(WorkAction::SetLanguage(language)));
            }
        }
        if self.button(ids!(revoke)).clicked(actions)
            && let Some(active) = scope.data.get::<AppState>().and_then(|s| s.active.as_ref())
        {
            // The same question and steps as removing the computer from the list.
            intents.push(AppAction::AskRemoveHost(active.record.id.clone()));
        }
        if self
            .view(ids!(archived))
            .finger_up(actions)
            .is_some_and(|up| up.was_tap())
        {
            intents.push(AppAction::Work(WorkAction::OpenArchived(None)));
        }
        for (slot, id) in HIDDEN_IDS.iter().enumerate() {
            if self.view(id).button(ids!(show)).clicked(actions)
                && let Some(path) = self.hidden.get(slot)
            {
                intents.push(AppAction::Work(WorkAction::ShowProject(path.clone())));
            }
        }
        for intent in intents {
            cx.widget_action(self.widget_uid(), &scope.path, intent);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        if let Some(state) = scope.data.get::<AppState>() {
            self.fill(cx, state);
        }
        self.view.draw_walk(cx, scope, walk)
    }
}

impl SettingsScreen {
    fn fill(&mut self, cx: &mut Cx2d, state: &AppState) {
        let width = cx.turtle().rect().size.x;
        for (id, title) in [
            (ids!(language_title), tr!("语言", "Language")),
            (ids!(device_title), tr!("这台手机", "This phone")),
            (
                ids!(conversations_title),
                tr!("会话与项目", "Conversations and projects"),
            ),
            (ids!(about_title), tr!("关于", "About")),
        ] {
            set_label(cx, &self.view(id).label(ids!(text)), title);
            set_label(cx, &self.view(id).label(ids!(count)), "");
        }
        // Each language keeps its own name in both interfaces, so it can be found in either.
        for (id, language, label) in [
            (ids!(system), Language::System, tr!("跟随系统", "System")),
            (ids!(chinese), Language::Chinese, tr!("中文", "中文")),
            (ids!(english), Language::English, tr!("English", "English")),
        ] {
            let button = self.button(id);
            style::set_button(cx, &button, label);
            let chosen = if state.work.language == language {
                1.0
            } else {
                0.0
            };
            button.apply_over(cx, live! { draw_bg: { chosen: (chosen) } });
        }
        set_label(
            cx,
            &self.label(ids!(language_note)),
            tr!(
                "立即生效，下次打开也保持。智能体的回答和文件名按电脑发来的原样显示。",
                "Applies now and stays. Agent replies and file names show as the computer sends them."
            ),
        );
        self.fill_device(cx, state, width);
        self.fill_conversations(cx, state, width);
        let app = trf!(
            "Arco Mobile {} · 协议 {}",
            "Arco Mobile {} · protocol {}",
            env!("CARGO_PKG_VERSION"),
            PROTOCOL_VERSION
        );
        set_label(cx, &self.label(ids!(app_version)), &app);
        let host = state
            .session()
            .and_then(|session| session.info())
            .map_or_else(
                || {
                    tr!(
                        "连接电脑后显示它的 Arco 版本。",
                        "Connect to see the computer's Arco version."
                    )
                    .to_owned()
                },
                |info| {
                    trf!(
                        "{}：Arco {}（{}）",
                        "{}: Arco {} ({})",
                        info.hostname,
                        info.version,
                        info.platform
                    )
                },
            );
        set_label(cx, &self.label(ids!(host_version)), &host);
    }

    fn fill_device(&mut self, cx: &mut Cx2d, state: &AppState, width: f64) {
        let record = state.active.as_ref().map(|active| &active.record);
        let device = state.session().map(|session| &session.workbench.device);
        let listed = device.and_then(|device| device.device.as_ref());
        let name = listed
            .map(|device| device.name.clone())
            .or_else(|| record.map(|record| record.device_name.clone()))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Arco Mobile".to_owned());
        set_label(
            cx,
            &self.label(ids!(device_name)),
            &text::one_line(&name, text::columns(width - 60.0, 12.0)),
        );
        let host = record.map_or("", |record| record.label.as_str());
        let detail = match (listed, device) {
            (Some(listed), _) => {
                let seen = listed
                    .last_seen_at
                    .map(super::ago)
                    .filter(|seen| !seen.is_empty())
                    .unwrap_or_else(|| tr!("未知", "unknown").to_owned());
                trf!(
                    "已与 {host} 配对，配对于 {}，最近连接 {seen}。",
                    "Paired with {host} {}; last connected {seen}.",
                    super::ago(listed.created_at)
                )
            }
            (None, Some(device)) if device.loading => {
                tr!("正在向电脑查询…", "Asking the computer…").to_owned()
            }
            (None, Some(device)) if device.error.is_some() => {
                device.error.clone().unwrap_or_default()
            }
            _ => trf!("已与 {host} 配对。", "Paired with {host}."),
        };
        set_label(cx, &self.label(ids!(device_detail)), &detail);
        set_label(
            cx,
            &self.label(ids!(device_note)),
            tr!(
                "配对的手机只能查看和撤销它自己；其他设备请在电脑的「远程访问」里管理。",
                "A paired phone sees and revokes only itself; manage other devices under Remote access on the computer."
            ),
        );
        let revoke = self.button(ids!(revoke));
        style::set_button(
            cx,
            &revoke,
            tr!("撤销这台手机的配对…", "Revoke this phone…"),
        );
        style::set_enabled(cx, &revoke, state.active.is_some());
    }

    fn fill_conversations(&mut self, cx: &mut Cx2d, state: &AppState, width: f64) {
        set_label(
            cx,
            &self.label(ids!(archived_label)),
            tr!("已归档会话", "Archived conversations"),
        );
        let hidden: Vec<(String, String)> = state.session().map_or_else(Vec::new, |session| {
            session
                .projects
                .iter()
                .filter(|project| project.hidden)
                .map(|project| (project.path.clone(), project.name.clone()))
                .collect()
        });
        self.view(ids!(hidden_box))
            .set_visible(cx, !hidden.is_empty());
        set_label(
            cx,
            &self.label(ids!(hidden_title)),
            &trf!("已隐藏的项目（{}）", "Hidden projects ({})", hidden.len()),
        );
        self.hidden = hidden.iter().map(|(path, _)| path.clone()).collect();
        for (slot, id) in HIDDEN_IDS.iter().enumerate() {
            let row = self.view(id);
            row.set_visible(cx, slot < hidden.len());
            if let Some((_, name)) = hidden.get(slot) {
                set_label(
                    cx,
                    &row.label(ids!(name)),
                    &text::one_line(name, text::columns(width - 140.0, 10.5)),
                );
                style::set_button(cx, &row.button(ids!(show)), tr!("显示", "Show"));
            }
        }
        let more = hidden.len().saturating_sub(HIDDEN_SLOTS);
        set_label(
            cx,
            &self.label(ids!(hidden_more)),
            &if more > 0 {
                trf!(
                    "还有 {more} 个，可在电脑上管理。",
                    "{more} more; manage them on the computer."
                )
            } else {
                String::new()
            },
        );
        self.view(ids!(hidden_more_box)).set_visible(cx, more > 0);
    }
}
