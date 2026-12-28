//! Settings: the computer and the way to it, how the app looks and reads, what it may do with the
//! phone, the interface language, what the computer keeps for this phone, the phone's pairing and
//! its revocation, and the versions in use. Only what a paired phone can use is here.

use arco_mobile_core::{i18n, tr, trf};
use makepad_widgets::*;

use crate::{
    kit::{
        composer_tray::{TrayLink, latency_text},
        controls::{StepSliderWidgetExt, SwitchWidgetRefExt},
    },
    platform,
    prefs::{Appearance, Language, Pref},
    services,
    state::{AppAction, AppState},
    style::{self, rgb, set_label},
    text,
    workbench::WorkAction,
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::kit::touch_scroll::*;
    use crate::screens::threads::GroupHeading;
    use crate::kit::controls::*;

    // A row: a tile with a white symbol, the title with a muted line under it, and a value.
    SettingsRow = <GroupRow> {
        padding: {left: 16, right: 14, top: 9, bottom: 9}
        spacing: 14
        draw_bg: { inset: 60.0 }
        tile = <SymbolTile> {}
        text_box = <View> {
            width: Fill, height: Fit { min: 30 }
            align: {y: 0.5}
            flow: Down, spacing: 1
            title = <LineText> {}
            subtitle_box = <View> {
                visible: false
                width: Fill, height: Fit
                subtitle = <Label> {
                    width: Fill
                    padding: 0
                    draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS), line_spacing: 1.3 } }
                }
            }
        }
        value_box = <View> {
            visible: false
            width: Fit, height: Fit
            value = <Label> {
                padding: 0
                draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_BODY) } }
            }
        }
        chevron = <View> {
            visible: false
            width: Fit, height: Fit
            <ChevronMark> {}
        }
    }

    // A row the user taps.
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
                off = { from: {all: Forward {duration: 0.22}}, apply: { draw_bg: { down: 0.0 } } }
                on = { from: {all: Forward {duration: 0.12}}, ease: InCubic, apply: { draw_bg: { down: 1.0 } } }
            }
        }
    }

    // A row that turns something on and off.
    SwitchRow = <SettingsRow> {
        cursor: Hand
        switch = <Switch> {}
    }

    // One of a few choices, with a check once chosen.
    ChoiceRow = <TapRow> {
        padding: {left: 16, right: 14, top: 9, bottom: 9}
        draw_bg: { inset: 16.0 }
        tile = { visible: false }
        chevron = { visible: false }
        check = <View> {
            visible: false
            width: Fit, height: Fit
            <CheckMark> {}
        }
    }

    // A heading, the card of rows, and a footnote.
    SettingsGroup = <View> {
        width: Fill, height: Fit
        flow: Down
        header = <GroupHeading> { padding: {top: 22} }
        card = <View> {
            width: Fill, height: Fit
            flow: Down
        }
        footer_box = <View> {
            visible: false
            width: Fill, height: Fit
            padding: {left: 32, right: 32, top: 7}
            footer = <MutedText> { width: Fill }
        }
    }

    // How a page looks in one appearance: a small drawing the user picks.
    ThemeCard = <View> {
        width: Fill, height: Fit
        flow: Down, spacing: 8
        align: {x: 0.5}
        padding: {top: 4, bottom: 4}
        cursor: Hand
        art = <View> {
            width: 62, height: 100
            show_bg: true
            draw_bg: {
                // 0 light, 1 dark, 0.5 both halves.
                instance night: 0.0
                instance chosen: 0.0
                uniform accent: (ARCO_PRIMARY)
                uniform rim: (ARCO_HAIRLINE_STRONG)
                fn pixel(self) -> vec4 {
                    let size = self.rect_size;
                    let p = self.pos * size;
                    let night = mix(step(0.75, self.night), step(size.x * 0.5, p.x), step(0.25, self.night) * step(self.night, 0.75));
                    let page = mix(#F2F2F7, #000000, night);
                    let card = mix(#FFFFFF, #2C2C2E, night);
                    let line = mix(#D1D1D6, #48484A, night);
                    let sdf = Sdf2d::viewport(p);
                    sdf.box(2.0, 2.0, size.x - 4.0, size.y - 4.0, 6.0);
                    sdf.fill_keep(page);
                    sdf.stroke(mix(self.rim, self.accent, self.chosen), mix(0.4, 1.2, self.chosen));
                    sdf.box(9.0, 13.0, 24.0, 5.0, 1.2);
                    sdf.fill(mix(#000000, #FFFFFF, night));
                    sdf.box(9.0, 24.0, size.x - 18.0, 25.0, 3.0);
                    sdf.fill(card);
                    sdf.box(13.0, 29.0, 9.0, 9.0, 1.4);
                    sdf.fill(#xD97757);
                    sdf.rect(26.0, 30.0, 20.0, 2.5);
                    sdf.rect(26.0, 35.5, 14.0, 2.0);
                    sdf.rect(13.0, 43.0, size.x - 26.0, 1.0);
                    sdf.fill(line);
                    sdf.box(9.0, 54.0, size.x - 18.0, 16.0, 3.0);
                    sdf.fill(card);
                    sdf.box(13.0, 58.0, 9.0, 8.0, 1.4);
                    sdf.fill(#x007AFF);
                    sdf.rect(26.0, 59.0, 18.0, 2.5);
                    sdf.rect(26.0, 63.5, 12.0, 2.0);
                    sdf.fill(line);
                    sdf.box(9.0, size.y - 21.0, size.x - 18.0, 10.0, 2.5);
                    sdf.fill(card);
                    return sdf.result;
                }
            }
        }
        name = <Label> {
            padding: 0
            draw_text: { color: (ARCO_TEXT), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } }
        }
        mark = <Symbol> { icon_walk: { width: 24, height: 24 } }
    }

    // A hidden project, with a word that shows it again.
    HiddenRow = <SettingsRow> {
        visible: false
        tile = { draw_bg: { color: (ARCO_GRAY) }, icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/hide.svg") } } }
        show = <MiniButton> {}
    }

    pub SettingsScreen = {{SettingsScreen}} {
        width: Fill, height: Fill
        flow: Down
        show_bg: true
        draw_bg: { color: (ARCO_DESK) }
        scroll = <TouchPage> {
            width: Fill, height: Fill
            content = {
                padding: {top: 0, bottom: 40}
                // The computer: what it is, how it is reached, and the way to another one.
                computer = <SettingsGroup> {
                    header = { visible: false }
                    margin: {top: 10}
                    card = {
                        host = <TapRow> {
                            padding: {left: 16, right: 14, top: 14, bottom: 14}
                            draw_bg: { last: 0.0, inset: 86.0 }
                            tile = {
                                width: 56, height: 56
                                draw_bg: { corner: 15.0, color: (ARCO_BLUE) }
                                icon = {
                                    icon_walk: { width: 34, height: 34 }
                                    draw_icon: { svg_file: dep("crate://self/resources/icons/computer.svg") }
                                }
                            }
                            text_box = { title = { draw_text: { text_style: <ArcoStrong> { font_size: 14.25 } } } }
                        }
                        route = <SettingsRow> {
                            draw_bg: { first: 0.0 }
                            tile = { draw_bg: { color: (ARCO_GREEN) }, icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/signal.svg") } } }
                            status = <View> {
                                width: Fit, height: Fit
                                spacing: 6
                                align: {y: 0.5}
                                status_dot = <SignalDot> { width: 8, height: 8 }
                                status_text = <Label> {
                                    padding: 0
                                    draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_PILL) } }
                                }
                            }
                        }
                    }
                }
                look = <SettingsGroup> {
                    card = {
                        <GroupRow> {
                            padding: {left: 12, right: 12, top: 14, bottom: 12}
                            draw_bg: { last: 0.0 }
                            light_theme = <ThemeCard> {}
                            dark_theme = <ThemeCard> { art = { draw_bg: { night: 1.0 } } }
                            auto_theme = <ThemeCard> { art = { draw_bg: { night: 0.5 } } }
                        }
                        // The size of a conversation's text, between a small and a large letter.
                        size_row = <GroupRow> {
                            flow: Down, spacing: 2
                            padding: {left: 16, right: 16, top: 12, bottom: 8}
                            draw_bg: { first: 0.0 }
                            <View> {
                                width: Fill, height: Fit
                                align: {y: 0.5}
                                size_title = <LineText> {}
                                size_value = <Label> {
                                    padding: 0
                                    draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_PILL) } }
                                }
                            }
                            <View> {
                                width: Fill, height: Fit
                                spacing: 8
                                align: {y: 0.5}
                                <Label> {
                                    padding: 0, text: "A"
                                    draw_text: { color: (ARCO_TEXT), text_style: <ArcoRegular> { font_size: 10.5 } }
                                }
                                size = <StepSlider> { steps: 5 }
                                <Label> {
                                    padding: 0, text: "A"
                                    draw_text: { color: (ARCO_TEXT), text_style: <ArcoRegular> { font_size: 17.0 } }
                                }
                            }
                        }
                    }
                }
                phone_use = <SettingsGroup> {
                    card = {
                        notify = <SwitchRow> {
                            draw_bg: { last: 0.0 }
                            tile = { draw_bg: { color: (ARCO_RED) }, icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/bell.svg") } } }
                        }
                        lock = <SwitchRow> {
                            draw_bg: { first: 0.0, last: 0.0 }
                            tile = { draw_bg: { color: (ARCO_GREEN) }, icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/lock.svg") } } }
                        }
                        haptics = <SwitchRow> {
                            draw_bg: { first: 0.0 }
                            tile = { draw_bg: { color: (ARCO_PURPLE) }, icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/touch.svg") } } }
                        }
                    }
                }
                language = <SettingsGroup> {
                    card = {
                        system = <ChoiceRow> { draw_bg: { last: 0.0 } }
                        chinese = <ChoiceRow> { draw_bg: { first: 0.0, last: 0.0 } }
                        english = <ChoiceRow> { draw_bg: { first: 0.0 } }
                    }
                }
                // What the computer keeps for this phone.
                on_host = <SettingsGroup> {
                    card = {
                        usage = <TapRow> {
                            draw_bg: { last: 0.0 }
                            tile = { draw_bg: { color: (ARCO_INDIGO) }, icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/usage.svg") } } }
                        }
                        changes = <TapRow> {
                            draw_bg: { first: 0.0, last: 0.0 }
                            tile = { draw_bg: { color: (ARCO_ORANGE) }, icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/changes.svg") } } }
                        }
                        archived = <TapRow> {
                            draw_bg: { first: 0.0 }
                            tile = { draw_bg: { color: (ARCO_TEAL) }, icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/archive.svg") } } }
                        }
                        h0 = <HiddenRow> { draw_bg: { first: 0.0, last: 0.0 } }
                        h1 = <HiddenRow> { draw_bg: { first: 0.0, last: 0.0 } }
                        h2 = <HiddenRow> { draw_bg: { first: 0.0, last: 0.0 } }
                        h3 = <HiddenRow> { draw_bg: { first: 0.0, last: 0.0 } }
                        h4 = <HiddenRow> { draw_bg: { first: 0.0, last: 0.0 } }
                        h5 = <HiddenRow> { draw_bg: { first: 0.0, last: 0.0 } }
                    }
                }
                phone = <SettingsGroup> {
                    card = {
                        device = <SettingsRow> {
                            draw_bg: { last: 0.0 }
                            tile = { draw_bg: { color: (ARCO_GRAY) }, icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/phone.svg") } } }
                        }
                        pairing = <SettingsRow> {
                            draw_bg: { first: 0.0, last: 0.0 }
                            tile = { draw_bg: { color: (ARCO_BLUE) }, icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/link.svg") } } }
                        }
                        revoke = <TapRow> {
                            draw_bg: { first: 0.0 }
                            chevron = { visible: false }
                            tile = { draw_bg: { color: (ARCO_RED) }, icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/remove.svg") } } }
                            text_box = { title = { draw_text: { color: (ARCO_DANGER) } } }
                        }
                    }
                }
                about = <SettingsGroup> {
                    card = {
                        app = <SettingsRow> {
                            draw_bg: { last: 0.0 }
                            tile = { draw_bg: { color: (ARCO_GRAY) }, icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/info.svg") } } }
                        }
                        host_app = <SettingsRow> {
                            draw_bg: { first: 0.0 }
                            tile = { draw_bg: { color: (ARCO_GRAY) }, icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/computer.svg") } } }
                        }
                        crash = <TapRow> {
                            visible: false
                            draw_bg: { first: 0.0 }
                            tile = { draw_bg: { color: (ARCO_ORANGE) }, icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/alert.svg") } } }
                        }
                    }
                }
            }
        }
    }
}

const HIDDEN_SLOTS: usize = 6;
const HIDDEN_IDS: [&[LiveId]; HIDDEN_SLOTS] =
    [ids!(h0), ids!(h1), ids!(h2), ids!(h3), ids!(h4), ids!(h5)];

const THEMES: [(&[LiveId], Appearance); 3] = [
    (ids!(light_theme), Appearance::Light),
    (ids!(dark_theme), Appearance::Dark),
    (ids!(auto_theme), Appearance::System),
];

const LANGUAGES: [(&[LiveId], Language); 3] = [
    (ids!(system), Language::System),
    (ids!(chinese), Language::Chinese),
    (ids!(english), Language::English),
];

/// What is beside the title of a row: the margins of the card, its padding, the tile and the gap.
const TITLE_MARGIN: f64 = 32.0 + 30.0 + 44.0;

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
}

impl Widget for SettingsScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let Some(state) = scope.data.get::<AppState>() else {
            return;
        };
        let mut intents = Vec::new();
        self.collect(actions, state, &mut intents);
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
#[derive(Default)]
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
    fn collect(&self, actions: &Actions, state: &AppState, intents: &mut Vec<AppAction>) {
        let tapped = |id: &[LiveId]| {
            self.view(id)
                .finger_up(actions)
                .is_some_and(|up| up.was_tap())
        };
        let prefs = &state.work.prefs;
        for (id, appearance) in THEMES {
            if tapped(id) {
                intents.push(AppAction::Set(Pref::Appearance(appearance)));
            }
        }
        for (id, language) in LANGUAGES {
            if tapped(id) {
                intents.push(AppAction::Set(Pref::Language(language)));
            }
        }
        if let Some(size) = self.step_slider(ids!(size)).moved(actions) {
            intents.push(AppAction::Set(Pref::TextSize(size)));
        }
        for (id, change) in [
            (ids!(notify), Pref::Notify(!prefs.notify)),
            (ids!(lock), Pref::Lock(!prefs.lock)),
            (ids!(haptics), Pref::Haptics(!prefs.haptics)),
        ] {
            if tapped(id) {
                intents.push(AppAction::Set(change));
            }
        }
        if tapped(ids!(host)) {
            intents.push(AppAction::OpenHosts);
        }
        if tapped(ids!(revoke))
            && let Some(active) = state.active.as_ref()
        {
            // The same question and steps as removing the computer from the list.
            intents.push(AppAction::AskRemoveHost(active.record.id.clone()));
        }
        if tapped(ids!(crash))
            && let Some(report) = state.exit_report.as_ref()
        {
            intents.push(AppAction::CopyText(report.text.clone()));
        }
        for (id, action) in [
            (ids!(usage), WorkAction::OpenUsage),
            (ids!(changes), WorkAction::OpenChanges),
            (ids!(archived), WorkAction::OpenArchived(None)),
        ] {
            if tapped(id) {
                intents.push(AppAction::Work(action));
            }
        }
        for (slot, id) in HIDDEN_IDS.iter().enumerate() {
            if self.view(id).button(ids!(show)).clicked(actions)
                && let Some(path) = self.hidden.get(slot)
            {
                intents.push(AppAction::Work(WorkAction::ShowProject(path.clone())));
            }
        }
    }

    fn fill(&mut self, cx: &mut Cx2d, state: &AppState, width: f64) {
        let columns = text::columns(width - TITLE_MARGIN, 12.0);
        self.fill_computer(cx, state, columns);
        self.fill_look(cx, state);
        self.fill_phone_use(cx, state);
        self.fill_language(cx, state);
        self.fill_on_host(cx, state);
        self.fill_phone(cx, state, columns);
        self.fill_about(cx, state);
    }

    /// The connected computer, and how this phone reaches it: through its relay or straight to
    /// its address, with the round trip.
    fn fill_computer(&mut self, cx: &mut Cx, state: &AppState, columns: usize) {
        fill_group(cx, &self.view(ids!(computer)), "", "");
        let record = state.active.as_ref().map(|active| &active.record);
        let session = state.session();
        let link = session.map_or(TrayLink::Offline, |session| TrayLink::of(session.link()));
        let system = session.and_then(|session| session.info()).map_or_else(
            || tr!("切换或添加电脑", "Switch or add computers").to_owned(),
            |info| format!("Arco {} · {}", info.version, platform_name(&info.platform)),
        );
        fill_row(
            cx,
            &self.view(ids!(host)),
            RowText {
                title: record.map_or(tr!("未连接", "Not connected"), |record| {
                    record.label.as_str()
                }),
                subtitle: &system,
                ..Default::default()
            },
        );
        let route = record.map(super::hosts::route_text).unwrap_or_default();
        fill_row(
            cx,
            &self.view(ids!(route)),
            RowText {
                title: tr!("连接方式", "Connection"),
                subtitle: &text::one_line(&route, columns.saturating_sub(6).max(12)),
                ..Default::default()
            },
        );
        let (label, dot) = link_status(link);
        let latency = session
            .and_then(|session| session.latency_ms())
            .filter(|_| link == TrayLink::Online);
        let label = latency.map_or_else(|| label.to_owned(), latency_text);
        set_label(cx, &self.label(ids!(status_text)), &label);
        let hollow = f64::from(link == TrayLink::Offline);
        let dot = rgb(dot);
        self.view(ids!(status_dot))
            .apply_over(cx, live! { draw_bg: { color: (dot), hollow: (hollow) } });
    }

    fn fill_look(&mut self, cx: &mut Cx, state: &AppState) {
        fill_group(cx, &self.view(ids!(look)), tr!("外观", "Appearance"), "");
        for (id, appearance) in THEMES {
            let card = self.view(id);
            let chosen = state.work.prefs.appearance == appearance;
            let title = match appearance {
                Appearance::Light => tr!("浅色", "Light"),
                Appearance::Dark => tr!("深色", "Dark"),
                Appearance::System => tr!("跟随系统", "Automatic"),
            };
            set_label(cx, &card.label(ids!(name)), title);
            let amount = f64::from(chosen);
            card.view(ids!(art))
                .apply_over(cx, live! { draw_bg: { chosen: (amount) } });
            let (symbol, color) = if chosen {
                (live_id!(done), style::BLUE)
            } else {
                (live_id!(pending), style::DISABLED)
            };
            style::set_symbol(cx, &card.widget(ids!(mark)), symbol, rgb(color));
        }
        let size = state.work.prefs.text_size;
        set_label(
            cx,
            &self.label(ids!(size_title)),
            tr!("会话文字大小", "Conversation text size"),
        );
        let name = match size {
            0 => tr!("小", "Small"),
            1 => tr!("较小", "Smaller"),
            2 => tr!("标准", "Default"),
            3 => tr!("大", "Large"),
            _ => tr!("特大", "Larger"),
        };
        set_label(cx, &self.label(ids!(size_value)), name);
        self.step_slider(ids!(size)).set(cx, size);
    }

    /// What the app may do with the phone; a phone that cannot has no row for it.
    fn fill_phone_use(&mut self, cx: &mut Cx, state: &AppState) {
        let offered = services::offered();
        let prefs = &state.work.prefs;
        fill_group(
            cx,
            &self.view(ids!(phone_use)),
            tr!("手机", "Phone"),
            if offered.notices {
                tr!(
                    "离开应用后，只要还有会话在进行，Arco 就保持连接，并在完成、失败或等你处理时通知。",
                    "While a conversation runs, Arco stays connected in the background and tells you when it finishes, fails or waits for you."
                )
            } else {
                ""
            },
        );
        let rows = [
            (
                ids!(notify),
                offered.notices,
                prefs.notify,
                tr!("通知", "Notifications"),
                "",
            ),
            (
                ids!(lock),
                offered.lock,
                prefs.lock,
                tr!("应用锁", "App lock"),
                tr!(
                    "打开时验证指纹、面容或锁屏密码",
                    "Asks for your fingerprint, face or screen lock"
                ),
            ),
            (
                ids!(haptics),
                offered.haptics,
                prefs.haptics,
                tr!("触感反馈", "Haptic feedback"),
                "",
            ),
        ];
        let shown: Vec<_> = rows
            .iter()
            .filter(|(_, offered, ..)| *offered)
            .map(|(id, ..)| *id)
            .collect();
        self.view(ids!(phone_use))
            .set_visible(cx, !shown.is_empty());
        for (id, offered, on, title, subtitle) in rows {
            let row = self.view(id);
            row.set_visible(cx, offered);
            fill_row(
                cx,
                &row,
                RowText {
                    title,
                    subtitle,
                    ..Default::default()
                },
            );
            row.switch(ids!(switch)).set(cx, on);
            let (first, last) = (shown.first() == Some(&id), shown.last() == Some(&id));
            style::place_in_group(cx, &self.widget(id), first, last);
        }
    }

    /// The interface language. Each keeps its own name in both interfaces, so it can be found
    /// in either.
    fn fill_language(&mut self, cx: &mut Cx, state: &AppState) {
        fill_group(cx, &self.view(ids!(language)), tr!("语言", "Language"), "");
        // Asked again on every fill: the phone's language can change while the app runs.
        let english = platform::preferred_language().is_some_and(|tag| i18n::tag_is_english(&tag));
        let system = if english { "English" } else { "简体中文" };
        for (id, language) in LANGUAGES {
            let row = self.view(id);
            let (title, value) = match language {
                Language::System => (tr!("跟随系统", "Automatic"), system),
                Language::Chinese => ("简体中文", ""),
                Language::English => ("English", ""),
            };
            fill_row(
                cx,
                &row,
                RowText {
                    title,
                    value,
                    ..Default::default()
                },
            );
            row.view(ids!(check))
                .set_visible(cx, state.work.prefs.language == language);
        }
    }

    /// What the computer keeps for this phone: its limits, uncommitted changes, archived
    /// conversations and hidden projects.
    fn fill_on_host(&mut self, cx: &mut Cx, state: &AppState) {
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
        for (id, title) in [
            (ids!(usage), tr!("用量", "Usage")),
            (ids!(changes), tr!("未提交的改动", "Uncommitted changes")),
            (ids!(archived), tr!("已归档会话", "Archived conversations")),
        ] {
            fill_row(
                cx,
                &self.view(id),
                RowText {
                    title,
                    ..Default::default()
                },
            );
        }
        self.hidden = hidden.iter().map(|(path, _)| path.clone()).collect();
        let shown = hidden.len().min(HIDDEN_SLOTS);
        style::place_in_group(cx, &self.widget(ids!(archived)), false, shown == 0);
        for (slot, id) in HIDDEN_IDS.iter().enumerate() {
            let row = self.view(id);
            row.set_visible(cx, slot < shown);
            if let Some((_, name)) = hidden.get(slot) {
                fill_row(
                    cx,
                    &row,
                    RowText {
                        title: name,
                        subtitle: tr!("已隐藏的项目", "Hidden project"),
                        ..Default::default()
                    },
                );
                style::set_button(cx, &row.button(ids!(show)), tr!("显示", "Show"));
                style::place_in_group(cx, &self.widget(id), false, slot + 1 == shown);
            }
        }
    }

    /// This phone's pairing as the computer lists it, and revoking it.
    fn fill_phone(&mut self, cx: &mut Cx, state: &AppState, columns: usize) {
        fill_group(
            cx,
            &self.view(ids!(phone)),
            tr!("配对", "Pairing"),
            tr!(
                "手机只能查看和撤销它自己；其他设备在电脑的「远程访问」里管理。",
                "A phone sees and revokes only itself; manage other devices under Remote access on the computer."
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
                title: tr!("这台手机", "This phone"),
                value: &text::one_line(&name, (columns / 2).max(8)),
                ..Default::default()
            },
        );
        let (value, subtitle) = match (listed, device) {
            (Some(listed), _) => (
                super::ago(listed.created_at),
                listed
                    .last_seen_at
                    .map(super::ago)
                    .filter(|seen| !seen.is_empty())
                    .map(|seen| trf!("最近连接：{seen}", "Last connected {seen}"))
                    .unwrap_or_default(),
            ),
            (None, Some(device)) if device.loading => (
                String::new(),
                tr!("正在向电脑查询…", "Asking the computer…").to_owned(),
            ),
            (None, Some(device)) => (String::new(), device.error.clone().unwrap_or_default()),
            (None, None) => (String::new(), String::new()),
        };
        fill_row(
            cx,
            &self.view(ids!(pairing)),
            RowText {
                title: tr!("配对时间", "Paired"),
                subtitle: &subtitle,
                value: &value,
            },
        );
        fill_row(
            cx,
            &self.view(ids!(revoke)),
            RowText {
                title: tr!("撤销这台手机的配对…", "Revoke this phone…"),
                ..Default::default()
            },
        );
    }

    /// The versions of this app and of Arco on the computer, and why the app last ended by
    /// itself.
    fn fill_about(&mut self, cx: &mut Cx, state: &AppState) {
        fill_group(cx, &self.view(ids!(about)), tr!("关于", "About"), "");
        fill_row(
            cx,
            &self.view(ids!(app)),
            RowText {
                title: "Arco Mobile",
                value: env!("CARGO_PKG_VERSION"),
                ..Default::default()
            },
        );
        let info = state.session().and_then(|session| session.info());
        fill_row(
            cx,
            &self.view(ids!(host_app)),
            RowText {
                title: tr!("电脑上的 Arco", "Arco on the computer"),
                value: info.map_or("—", |info| info.version.as_str()),
                ..Default::default()
            },
        );
        let report = state.exit_report.as_ref();
        self.view(ids!(crash)).set_visible(cx, report.is_some());
        style::place_in_group(cx, &self.widget(ids!(host_app)), false, report.is_none());
        if let Some(report) = report {
            fill_row(
                cx,
                &self.view(ids!(crash)),
                RowText {
                    title: tr!("异常退出记录", "Last unexpected exit"),
                    subtitle: tr!(
                        "点一下复制原因，不含会话内容",
                        "Tap to copy the reason. It holds no conversation."
                    ),
                    value: &super::ago(report.time as i64),
                },
            );
        }
    }
}

/// What the computer's row says about the connection, and its dot's color.
fn link_status(link: TrayLink) -> (&'static str, u32) {
    match link {
        TrayLink::Online => (tr!("已连接", "Connected"), style::GREEN),
        TrayLink::Connecting => (tr!("连接中…", "Connecting…"), style::BLUE),
        TrayLink::Reconnecting => (tr!("重新连接中…", "Reconnecting…"), style::ORANGE),
        TrayLink::Offline => (tr!("离线", "Offline"), style::MUTED),
        TrayLink::Refused => (tr!("已拒绝", "Refused"), style::RED),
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
        assert_eq!(link_status(TrayLink::Online).0, "已连接");
        let offline = TrayLink::of(&Link::Offline { reason: "x".into() });
        assert_eq!(link_status(offline).1, style::MUTED);
        assert_eq!(platform_name("macos"), "macOS");
        assert_eq!(platform_name("freebsd"), "freebsd");
        assert_eq!(latency_text(0), "<1 ms");
        assert_eq!(latency_text(42), "42 ms");
    }
}
