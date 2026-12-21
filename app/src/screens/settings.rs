//! Settings, laid out like Kettu's: white group cards on a grey page, a muted heading over each
//! and a footnote under some, rows with an icon, a title, a value and a chevron. Only what a
//! paired phone can use is here: the connected computer with its round trip and adding
//! another, what the computer keeps for this phone (archived conversations and hidden
//! projects), this phone's pairing and its revocation, the interface language, how the phone
//! reaches the computer, and the versions in use.

use arco_mobile_core::{i18n, proto::PROTOCOL_VERSION, tr, trf};
use makepad_widgets::*;

use crate::{
    kit::prompt_input::{TrayLink, latency_text},
    state::{AppAction, AppState},
    style::{self, rgb, set_label},
    text,
    workbench::{Appearance, Language, WorkAction},
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    // Kettu's settings row: a 24-unit icon column, the title with a muted line under it, a
    // value and a chevron.
    SettingsRow = <View> {
        width: Fill, height: Fit
        padding: {left: 13, right: 13, top: 10, bottom: 10}
        spacing: 12
        align: {y: 0.5}
        show_bg: true
        draw_bg: {
            color: #00000000
            instance hover: 0.0
            instance down: 0.0
            uniform press: (ARCO_PRESS)
            fn pixel(self) -> vec4 {
                // Pressed: a soft rounded fill inside the row, clear of the card's corners.
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(4.0, 3.0, self.rect_size.x - 8.0, self.rect_size.y - 6.0, 5.0);
                sdf.fill(mix(self.color, self.press, self.down));
                return sdf.result;
            }
        }
        icon_box = <RoundedView> {
            width: 30, height: 30
            align: {x: 0.5, y: 0.5}
            draw_bg: {color: (ARCO_SURFACE_MUTED), border_radius: 5.0}
            icon = <Icon> {
                icon_walk: { width: 16, height: 16 }
                draw_icon: { color: (ARCO_ICON) }
            }
        }
        text_box = <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 2
            title = <Label> {
                width: Fill
                padding: 0
                draw_text: { color: (ARCO_TEXT), text_style: <ConversationStrong> { font_size: 11.25 } }
            }
            subtitle_box = <View> {
                visible: false
                width: Fill, height: Fit
                subtitle = <Label> {
                    width: Fill
                    padding: 0
                    draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: (ARCO_SIZE_FACTS), line_spacing: 1.3 } }
                }
            }
        }
        value_box = <View> {
            visible: false
            width: Fit, height: Fit
            value = <Label> {
                padding: 0
                draw_text: { color: (ARCO_TEXT2), text_style: <ConversationBody> { font_size: (ARCO_SIZE_PILL) } }
            }
        }
        chevron = <View> {
            visible: false
            width: Fit, height: Fit
            <Icon> {
                icon_walk: { width: 8, height: 14 }
                draw_icon: { svg_file: dep("crate://self/resources/icons/next.svg"), color: (ARCO_FAINT) }
            }
        }
    }

    // A row the user taps: the pointer, Kettu's soft fill while pressed, and a chevron.
    TapRow = <SettingsRow> {
        cursor: Hand
        chevron = { visible: true }
        animator: {
            hover = {
                default: off
                off = { from: {all: Forward {duration: 0.0}}, apply: { draw_bg: { hover: 0.0 } } }
                on = { from: {all: Forward {duration: 0.0}}, apply: { draw_bg: { hover: 1.0 } } }
            }
            down = {
                default: off
                off = { from: {all: Forward {duration: 0.14}}, apply: { draw_bg: { down: 0.0 } } }
                on = { from: {all: Forward {duration: 0.0}}, apply: { draw_bg: { down: 1.0 } } }
            }
        }
    }

    // A language: Kettu's radio, a blue disc with a white check once chosen.
    RadioRow = <TapRow> {
        icon_box = { visible: false }
        chevron = { visible: false }
        radio = <View> {
            width: 24, height: 24
            show_bg: true
            draw_bg: {
                instance chosen: 0.0
                uniform ring: (ARCO_HAIRLINE_STRONG)
                uniform disc: (ARCO_PRIMARY)
                fn pixel(self) -> vec4 {
                    let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                    let c = self.rect_size * 0.5;
                    if self.chosen > 0.5 {
                        sdf.circle(c.x, c.y, 12.0);
                        sdf.fill(self.disc);
                        sdf.move_to(c.x - 5.0, c.y + 0.3);
                        sdf.line_to(c.x - 1.6, c.y + 3.6);
                        sdf.line_to(c.x + 5.0, c.y - 3.2);
                        sdf.stroke(#FFFFFF, 0.9);
                    } else {
                        sdf.circle(c.x, c.y, 10.25);
                        sdf.stroke(self.ring, 0.75);
                    }
                    return sdf.result;
                }
            }
        }
    }

    // Kettu's settings group: a muted heading, the card of rows, and a footnote.
    SettingsGroup = <View> {
        width: Fill, height: Fit
        flow: Down
        header = <View> {
            width: Fill, height: Fit
            padding: {left: 6, right: 6, bottom: 7}
            text = <Label> {
                width: Fill
                padding: 0
                draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_SECTION) } }
            }
        }
        card = <GroupCard> {}
        footer_box = <View> {
            visible: false
            width: Fill, height: Fit
            padding: {left: 8, right: 8, top: 7}
            footer = <Label> {
                width: Fill
                padding: 0
                draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_FACTS), line_spacing: 1.3 } }
            }
        }
    }

    // A hidden project, under a hairline, with Kettu's blue text action to show it again.
    HiddenRow = <View> {
        visible: false
        width: Fill, height: Fit
        flow: Down
        <RowDivider> {}
        <SettingsRow> {
            icon_box = { icon = {
                icon_walk: { width: 18, height: 14 }
                draw_icon: { svg_file: dep("crate://self/resources/icons/folder.svg") }
            } }
            show = <MiniButton> {
                draw_text: {
                    color: (ARCO_PRIMARY)
                    color_hover: (ARCO_PRIMARY)
                    color_down: (ARCO_PRIMARY_INK)
                    color_focus: (ARCO_PRIMARY)
                    text_style: <THEME_FONT_BOLD> { font_size: (ARCO_SIZE_FACTS) }
                }
            }
        }
    }

    pub SettingsScreen = {{SettingsScreen}} {
        width: Fill, height: Fill
        flow: Down
        show_bg: true
        draw_bg: { color: (ARCO_DESK) }
        scroll = <ScrollYView> {
            width: Fill, height: Fill
            flow: Down, spacing: 20
            padding: {left: 16, right: 16, top: 14, bottom: 36}
            computer = <SettingsGroup> {
                card = {
                    host = <SettingsRow> {
                        icon_box = { icon = {
                            icon_walk: { width: 20, height: 17 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/computer.svg"), color: (ARCO_TEXT) }
                        } }
                        status = <View> {
                            width: Fit, height: Fit
                            spacing: 6
                            align: {y: 0.5}
                            status_dot = <SignalDot> { width: 7, height: 7 }
                            status_text = <Label> {
                                padding: 0
                                draw_text: { color: (ARCO_TEXT2), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_FACTS) } }
                            }
                            // Kettu's route tag: the round trip while online.
                            latency_tag = <View> {
                                visible: false
                                width: Fit, height: Fit
                                padding: {left: 6, right: 6, top: 2, bottom: 2}
                                show_bg: true
                                draw_bg: {
                                    color: (ARCO_SUBTLE)
                                    fn pixel(self) -> vec4 {
                                        let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                                        sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, 3.0);
                                        sdf.fill(self.color);
                                        return sdf.result;
                                    }
                                }
                                latency = <Label> {
                                    padding: 0
                                    draw_text: { color: (ARCO_TEXT2), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_TAG) } }
                                }
                            }
                        }
                    }
                    <RowDivider> {}
                    add_host = <TapRow> {
                        icon_box = { icon = {
                            icon_walk: { width: 18, height: 18 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/add.svg"), color: (ARCO_PRIMARY) }
                        } }
                        text_box = { title = { draw_text: { color: (ARCO_PRIMARY) } } }
                    }
                }
            }
            // What the computer keeps for this phone, its usage first as in Kettu's "On your
            // computer".
            on_host = <SettingsGroup> {
                card = {
                    usage = <TapRow> {
                        icon_box = { icon = {
                            icon_walk: { width: 20, height: 20 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/usage.svg") }
                        } }
                    }
                    <RowDivider> {}
                    archived = <TapRow> {
                        icon_box = { icon = {
                            icon_walk: { width: 20, height: 18 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/archive.svg") }
                        } }
                    }
                    h0 = <HiddenRow> {}
                    h1 = <HiddenRow> {}
                    h2 = <HiddenRow> {}
                    h3 = <HiddenRow> {}
                    h4 = <HiddenRow> {}
                    h5 = <HiddenRow> {}
                }
            }
            phone = <SettingsGroup> {
                card = {
                    device = <SettingsRow> {
                        icon_box = { icon = {
                            icon_walk: { width: 12, height: 20 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/phone.svg") }
                        } }
                    }
                    <RowDivider> {}
                    pairing = <SettingsRow> {
                        icon_box = { icon = {
                            icon_walk: { width: 16, height: 20 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/lock.svg") }
                        } }
                    }
                    <RowDivider> {}
                    revoke = <TapRow> {
                        chevron = { visible: false }
                        icon_box = { icon = {
                            icon_walk: { width: 18, height: 18 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/remove.svg"), color: (ARCO_DANGER) }
                        } }
                        text_box = { title = { draw_text: { color: (ARCO_DANGER) } } }
                    }
                }
            }
            appearance = <SettingsGroup> {
                card = {
                    auto_theme = <RadioRow> {}
                    <RowDivider> { margin: {left: 14} }
                    light_theme = <RadioRow> {}
                    <RowDivider> { margin: {left: 14} }
                    dark_theme = <RadioRow> {}
                }
            }
            language = <SettingsGroup> {
                card = {
                    system = <RadioRow> {}
                    <RowDivider> { margin: {left: 14} }
                    chinese = <RadioRow> {}
                    <RowDivider> { margin: {left: 14} }
                    english = <RadioRow> {}
                }
            }
            connection = <SettingsGroup> {
                card = {
                    route = <SettingsRow> {
                        icon_box = { icon = {
                            icon_walk: { width: 18, height: 17 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/signal.svg") }
                        } }
                    }
                }
            }
            about = <SettingsGroup> {
                card = {
                    app = <SettingsRow> {
                        icon_box = { icon = {
                            icon_walk: { width: 20, height: 20 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/info.svg") }
                        } }
                    }
                    <RowDivider> {}
                    protocol = <SettingsRow> {
                        icon_box = { icon = {
                            icon_walk: { width: 18, height: 18 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/spark.svg") }
                        } }
                    }
                    <RowDivider> {}
                    host_app = <SettingsRow> {
                        icon_box = { icon = {
                            icon_walk: { width: 20, height: 17 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/computer.svg") }
                        } }
                    }
                }
            }
        }
    }
}

const HIDDEN_SLOTS: usize = 6;
const HIDDEN_IDS: [&[LiveId]; HIDDEN_SLOTS] =
    [ids!(h0), ids!(h1), ids!(h2), ids!(h3), ids!(h4), ids!(h5)];

/// Room the rows' text leaves for a title on one line: the page's and the card's padding, the
/// icon column and its gap, and a value or action beside it.
const TITLE_MARGIN: f64 = 32.0 + 28.0 + 36.0;

#[derive(Live, LiveHook, Widget)]
pub struct SettingsScreen {
    #[deref]
    view: View,
    /// The hidden project each slot showed when it was drawn.
    #[rust]
    hidden: Vec<String>,
    /// The app and session revisions and the width the page was filled at: nothing is set
    /// again while they stay.
    #[rust]
    filled: Option<(u64, u64, i64)>,
    /// The phone prefers English, asked once: on Android it is a call into Java.
    #[rust]
    system_english: Option<bool>,
}

impl Widget for SettingsScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let tapped = |view: ViewRef| view.finger_up(actions).is_some_and(|up| up.was_tap());
        let mut intents = Vec::new();
        for (id, mode) in [
            (ids!(auto_theme), Appearance::System),
            (ids!(light_theme), Appearance::Light),
            (ids!(dark_theme), Appearance::Dark),
        ] {
            if tapped(self.view(id)) {
                intents.push(AppAction::Work(WorkAction::SetAppearance(mode)));
            }
        }
        for (id, language) in [
            (ids!(system), Language::System),
            (ids!(chinese), Language::Chinese),
            (ids!(english), Language::English),
        ] {
            if tapped(self.view(id)) {
                intents.push(AppAction::Work(WorkAction::SetLanguage(language)));
            }
        }
        if tapped(self.view(ids!(revoke)))
            && let Some(active) = scope.data.get::<AppState>().and_then(|s| s.active.as_ref())
        {
            // The same question and steps as removing the computer from the list.
            intents.push(AppAction::AskRemoveHost(active.record.id.clone()));
        }
        if tapped(self.view(ids!(usage))) {
            intents.push(AppAction::Work(WorkAction::OpenUsage));
        }
        if tapped(self.view(ids!(archived))) {
            intents.push(AppAction::Work(WorkAction::OpenArchived(None)));
        }
        if tapped(self.view(ids!(add_host))) {
            intents.push(AppAction::AddHost);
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
            let width = cx.turtle().rect().size.x;
            // The page shows the computer, its projects and this phone, never streamed text.
            let session = state
                .session()
                .map_or(0, |session| session.controls_revision());
            let key = (state.revision, session, width.round() as i64);
            if self.filled != Some(key) {
                self.filled = Some(key);
                self.fill(cx, state, width);
            }
        }
        self.view.draw_walk(cx, scope, walk)
    }
}

/// One row's text: its title, the muted line under it and the value on the right; empty
/// parts hide.
struct RowText<'a> {
    title: &'a str,
    subtitle: &'a str,
    value: &'a str,
}

fn fill_row(cx: &mut Cx, row: &ViewRef, text: RowText) {
    set_label(cx, &row.label(ids!(title)), text.title);
    row.view(ids!(subtitle_box))
        .set_visible(cx, !text.subtitle.is_empty());
    set_label(cx, &row.label(ids!(subtitle)), text.subtitle);
    row.view(ids!(value_box))
        .set_visible(cx, !text.value.is_empty());
    set_label(cx, &row.label(ids!(value)), text.value);
}

fn fill_group(cx: &mut Cx, group: &ViewRef, header: &str, footer: &str) {
    set_label(cx, &group.label(ids!(header.text)), header);
    group
        .view(ids!(footer_box))
        .set_visible(cx, !footer.is_empty());
    set_label(cx, &group.label(ids!(footer)), footer);
}

impl SettingsScreen {
    fn fill(&mut self, cx: &mut Cx2d, state: &AppState, width: f64) {
        let columns = text::columns(width - TITLE_MARGIN, 12.0);
        self.fill_computer(cx, state, columns);
        self.fill_on_host(cx, state, columns);
        self.fill_phone(cx, state, columns);
        fill_group(cx, &self.view(ids!(appearance)), tr!("外观", "Appearance"), "");
        for (id, mode, title) in [
            (ids!(auto_theme), Appearance::System, tr!("跟随系统", "System")),
            (ids!(light_theme), Appearance::Light, tr!("浅色", "Light")),
            (ids!(dark_theme), Appearance::Dark, tr!("深色", "Dark")),
        ] {
            let row = self.view(id);
            fill_row(cx, &row, RowText { title, subtitle: "", value: "" });
            let chosen = f64::from(state.work.appearance == mode);
            row.view(ids!(radio))
                .apply_over(cx, live! { draw_bg: { chosen: (chosen) } });
        }
        self.fill_language(cx, state);
        self.fill_connection(cx, state, columns);
        self.fill_about(cx, state);
    }

    /// The connected computer, its connection and round trip like Kettu's host row, and adding
    /// another.
    fn fill_computer(&mut self, cx: &mut Cx, state: &AppState, columns: usize) {
        fill_group(cx, &self.view(ids!(computer)), tr!("电脑", "Computer"), "");
        let record = state.active.as_ref().map(|active| &active.record);
        let session = state.session();
        let info = session.and_then(|session| session.info());
        let link = session.map_or(TrayLink::Offline, |session| TrayLink::of(session.link()));
        let latency = session
            .and_then(|session| session.latency_ms())
            .filter(|_| link == TrayLink::Online);
        // The status, and the round trip's tag after it, take columns from the name.
        let status_columns = if latency.is_some() { 14 } else { 8 };
        let name = record.map_or_else(
            || tr!("未连接", "Not connected").to_owned(),
            |record| text::one_line(&record.label, columns.saturating_sub(status_columns)),
        );
        let subtitle = info.map_or_else(String::new, |info| {
            trf!(
                "Arco {} · {}",
                "Arco {} · {}",
                info.version,
                platform_name(&info.platform)
            )
        });
        fill_row(
            cx,
            &self.view(ids!(host)),
            RowText {
                title: &name,
                subtitle: &subtitle,
                value: "",
            },
        );
        let relay = record.is_some_and(|record| record.relay.is_some());
        let (label, dot) = link_status(link, relay);
        set_label(cx, &self.label(ids!(host.status_text)), label);
        let hollow = if link == TrayLink::Offline { 1.0 } else { 0.0 };
        let dot = rgb(dot);
        self.view(ids!(host.status_dot))
            .apply_over(cx, live! { draw_bg: { color: (dot), hollow: (hollow) } });
        let tag = self.view(ids!(host.latency_tag));
        tag.set_visible(cx, latency.is_some());
        if let Some(ms) = latency {
            let (ink, fill) = latency_tone(ms);
            let (ink, fill) = (rgb(ink), rgb(fill));
            tag.apply_over(cx, live! { draw_bg: { color: (fill) } });
            let tag_text = self.label(ids!(host.latency));
            tag_text.apply_over(cx, live! { draw_text: { color: (ink) } });
            set_label(cx, &tag_text, &latency_text(ms));
        }
        fill_row(
            cx,
            &self.view(ids!(add_host)),
            RowText {
                title: tr!("添加电脑…", "Add a computer…"),
                subtitle: "",
                value: "",
            },
        );
    }

    /// What the computer keeps for this phone: archived conversations and hidden projects.
    fn fill_on_host(&mut self, cx: &mut Cx, state: &AppState, columns: usize) {
        let hidden: Vec<(String, String)> = state.session().map_or_else(Vec::new, |session| {
            session
                .projects
                .iter()
                .filter(|project| project.hidden)
                .map(|project| (project.path.clone(), project.name.clone()))
                .collect()
        });
        let more = hidden.len().saturating_sub(HIDDEN_SLOTS);
        let footer = if more > 0 {
            trf!(
                "另有 {more} 个隐藏的项目，可在电脑上管理。",
                "{more} more hidden projects; manage them on the computer."
            )
        } else if hidden.is_empty() {
            String::new()
        } else {
            tr!(
                "隐藏的项目不在列表中显示，文件夹和会话仍在电脑上。",
                "Hidden projects stay off the lists; their folders and conversations stay on the computer."
            )
            .to_owned()
        };
        fill_group(
            cx,
            &self.view(ids!(on_host)),
            tr!("在这台电脑上", "On this computer"),
            &footer,
        );
        fill_row(
            cx,
            &self.view(ids!(usage)),
            RowText {
                title: tr!("用量", "Usage"),
                subtitle: tr!("各智能体的额度", "Each agent's limits"),
                value: "",
            },
        );
        fill_row(
            cx,
            &self.view(ids!(archived)),
            RowText {
                title: tr!("已归档会话", "Archived conversations"),
                subtitle: "",
                value: "",
            },
        );
        self.hidden = hidden.iter().map(|(path, _)| path.clone()).collect();
        for (slot, id) in HIDDEN_IDS.iter().enumerate() {
            let row = self.view(id);
            row.set_visible(cx, slot < hidden.len());
            if let Some((_, name)) = hidden.get(slot) {
                let title = text::one_line(name, columns.saturating_sub(6));
                fill_row(
                    cx,
                    &row,
                    RowText {
                        title: &title,
                        subtitle: tr!("已隐藏", "Hidden"),
                        value: "",
                    },
                );
                style::set_button(cx, &row.button(ids!(show)), tr!("显示", "Show"));
            }
        }
    }

    /// This phone's pairing as the computer lists it, and revoking it.
    fn fill_phone(&mut self, cx: &mut Cx, state: &AppState, columns: usize) {
        fill_group(
            cx,
            &self.view(ids!(phone)),
            tr!("这台手机", "This phone"),
            tr!(
                "配对的手机只能查看和撤销它自己；其他设备请在电脑的「远程访问」里管理。",
                "A paired phone sees and revokes only itself; manage other devices under Remote access on the computer."
            ),
        );
        let record = state.active.as_ref().map(|active| &active.record);
        let device = state.session().map(|session| &session.workbench.device);
        let listed = device.and_then(|device| device.device.as_ref());
        let name = listed
            .map(|device| device.name.clone())
            .or_else(|| record.map(|record| record.device_name.clone()))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Arco Mobile".to_owned());
        fill_row(
            cx,
            &self.view(ids!(device)),
            RowText {
                title: tr!("名称", "Name"),
                subtitle: "",
                value: &text::one_line(&name, (columns / 2).max(8)),
            },
        );
        let (value, subtitle) = match (listed, device) {
            (Some(listed), _) => {
                let seen = listed
                    .last_seen_at
                    .map(super::ago)
                    .filter(|seen| !seen.is_empty())
                    .unwrap_or_else(|| tr!("未知", "unknown").to_owned());
                (
                    super::ago(listed.created_at),
                    trf!("最近连接：{seen}", "Last connected {seen}"),
                )
            }
            (None, Some(device)) if device.loading => (
                String::new(),
                tr!("正在向电脑查询…", "Asking the computer…").to_owned(),
            ),
            (None, Some(device)) if device.error.is_some() => {
                (String::new(), device.error.clone().unwrap_or_default())
            }
            _ => (String::new(), String::new()),
        };
        let host = record.map_or("", |record| record.label.as_str());
        let title = trf!("已与 {host} 配对", "Paired with {host}");
        fill_row(
            cx,
            &self.view(ids!(pairing)),
            RowText {
                title: &text::one_line(&title, columns),
                subtitle: &subtitle,
                value: &value,
            },
        );
        fill_row(
            cx,
            &self.view(ids!(revoke)),
            RowText {
                title: tr!("撤销这台手机的配对…", "Revoke this phone…"),
                subtitle: "",
                value: "",
            },
        );
    }

    /// The interface language as Kettu's radio rows. Each language keeps its own name in
    /// both interfaces, so it can be found in either.
    fn fill_language(&mut self, cx: &mut Cx, state: &AppState) {
        fill_group(
            cx,
            &self.view(ids!(language)),
            tr!("语言", "Language"),
            tr!(
                "立即生效，下次打开也保持。智能体的回答和文件名按电脑发来的原样显示。",
                "Applies now and stays. Agent replies and file names show as the computer sends them."
            ),
        );
        let english = *self.system_english.get_or_insert_with(|| {
            crate::platform::preferred_language().is_some_and(|tag| i18n::tag_is_english(&tag))
        });
        let system = if english { "English" } else { "简体中文" };
        let system_note = trf!("当前系统语言：{system}", "System language: {system}");
        for (id, language, title, subtitle) in [
            (
                ids!(system),
                Language::System,
                tr!("跟随系统", "Follow the system"),
                system_note.as_str(),
            ),
            (
                ids!(chinese),
                Language::Chinese,
                "简体中文",
                tr!("", "Chinese, Simplified"),
            ),
            (ids!(english), Language::English, "English", tr!("英语", "")),
        ] {
            let row = self.view(id);
            fill_row(
                cx,
                &row,
                RowText {
                    title,
                    subtitle,
                    value: "",
                },
            );
            let chosen = if state.work.language == language {
                1.0
            } else {
                0.0
            };
            row.view(ids!(radio))
                .apply_over(cx, live! { draw_bg: { chosen: (chosen) } });
        }
    }

    /// How this phone reaches the computer: through its relay, or straight to its address.
    fn fill_connection(&mut self, cx: &mut Cx, state: &AppState, columns: usize) {
        fill_group(
            cx,
            &self.view(ids!(connection)),
            tr!("连接", "Connection"),
            "",
        );
        let record = state.active.as_ref().map(|active| &active.record);
        let (value, origin) = match record {
            Some(record) if record.relay.is_some() => {
                (tr!("中继", "Relay"), record.origin.to_string())
            }
            Some(record) => (tr!("直连", "Direct"), record.origin.to_string()),
            None => (tr!("未连接", "Not connected"), String::new()),
        };
        fill_row(
            cx,
            &self.view(ids!(route)),
            RowText {
                title: tr!("连接方式", "Route"),
                subtitle: &text::one_line(&origin, columns + 6),
                value,
            },
        );
    }

    /// The versions of this app, of the protocol and of Arco on the computer.
    fn fill_about(&mut self, cx: &mut Cx, state: &AppState) {
        fill_group(cx, &self.view(ids!(about)), tr!("关于", "About"), "");
        fill_row(
            cx,
            &self.view(ids!(app)),
            RowText {
                title: "Arco Mobile",
                subtitle: "",
                value: env!("CARGO_PKG_VERSION"),
            },
        );
        fill_row(
            cx,
            &self.view(ids!(protocol)),
            RowText {
                title: tr!("协议版本", "Protocol"),
                subtitle: "",
                value: &PROTOCOL_VERSION.to_string(),
            },
        );
        let info = state.session().and_then(|session| session.info());
        let (value, subtitle) = info.map_or_else(
            || {
                (
                    String::new(),
                    tr!(
                        "连接电脑后显示它的 Arco 版本。",
                        "Connect to see the computer's Arco version."
                    )
                    .to_owned(),
                )
            },
            |info| {
                (
                    info.version.clone(),
                    format!("{} · {}", info.hostname, platform_name(&info.platform)),
                )
            },
        );
        fill_row(
            cx,
            &self.view(ids!(host_app)),
            RowText {
                title: tr!("电脑上的 Arco", "Arco on the computer"),
                subtitle: &subtitle,
                value: &value,
            },
        );
    }
}

/// What the computer row says about the connection, and its dot's colour, like Kettu's.
fn link_status(link: TrayLink, relay: bool) -> (&'static str, u32) {
    match link {
        TrayLink::Online if relay => (tr!("中继在线", "Via relay"), style::ARCO_ONLINE),
        TrayLink::Online => (tr!("已连接", "Connected"), style::ARCO_ONLINE),
        TrayLink::Connecting => (tr!("连接中…", "Connecting…"), 0x0060E2),
        TrayLink::Reconnecting => (tr!("重新连接中…", "Reconnecting…"), style::ARCO_WARNING),
        TrayLink::Offline => (tr!("离线", "Offline"), style::ARCO_MUTED),
        TrayLink::Refused => (tr!("已拒绝", "Refused"), style::ARCO_DANGER),
    }
}

/// The ink and fill of the round trip's tag, like Kettu's route tag: green below 80 ms, grey
/// from there.
fn latency_tone(ms: u64) -> (u32, u32) {
    if ms < 80 {
        (style::ARCO_SUCCESS_INK, style::ARCO_SUCCESS_TINT)
    } else {
        (style::ARCO_TEXT2, style::ARCO_SUBTLE)
    }
}

/// The computer's system by the name its users know.
fn platform_name(platform: &str) -> &str {
    match platform {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use arco_mobile_core::session::Link;

    use super::*;

    #[test]
    fn the_computer_row_names_the_connection() {
        assert_eq!(link_status(TrayLink::Online, false).0, "已连接");
        assert_eq!(link_status(TrayLink::Online, true).0, "中继在线");
        assert_eq!(
            link_status(TrayLink::of(&Link::Offline { reason: "x".into() }), false).1,
            style::ARCO_MUTED
        );
        assert_eq!(platform_name("macos"), "macOS");
        assert_eq!(platform_name("freebsd"), "freebsd");
    }

    #[test]
    fn a_quick_round_trip_is_tagged_green() {
        assert_eq!(latency_tone(79).0, style::ARCO_SUCCESS_INK);
        assert_eq!(latency_tone(80), (style::ARCO_TEXT2, style::ARCO_SUBTLE));
        assert_eq!(latency_text(0), "<1 ms");
        assert_eq!(latency_text(42), "42 ms");
    }
}
