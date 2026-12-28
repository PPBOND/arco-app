//! The tray around the composer: its footer names the computer, the project and the tightest plan
//! limit, and folds while the soft keyboard is up.

use arco_mobile_core::{session::Link, tr, trf};
use makepad_widgets::*;

use crate::{
    plan_limits::LimitMeter,
    style::{self, rgb, rgba},
    text::{self, column_width, columns_of},
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::widgets::*;
    use link::shaders::*;
    use crate::style::*;
    use crate::kit::prompt_input::*;

    // The end of a conversation's page: the composer, and under it a line about the computer,
    // the project and what is left of the plan and the context.
    pub ComposerTray = {{ComposerTray}} {
        width: Fill, height: Fit
        padding: {left: 4, right: 4, top: 0, bottom: 4}
        tray = <View> {
            width: Fill, height: Fit
            flow: Down
            prompt = <PromptInput> {}
            footer = <View> {
                width: Fill, height: 26
                padding: {left: 18, right: 18, bottom: 4}
                spacing: 10
                align: {y: 0.5}
                host_box = <View> {
                    width: Fit, height: Fit
                    spacing: 5
                    align: {y: 0.5}
                    // The computer, with its connection signal at the top right.
                    <View> {
                        width: 17, height: 16
                        flow: Overlay
                        <View> {
                            width: Fill, height: Fill
                            align: {x: 0.5, y: 0.5}
                            <Icon> {
                                icon_walk: { width: 16, height: 16 }
                                draw_icon: { svg_file: dep("crate://self/resources/icons/computer.svg"), color: (ARCO_ICON) }
                            }
                        }
                        <View> {
                            width: Fill, height: Fill
                            align: {x: 1.0, y: 0.0}
                            signal = <SignalDot> {}
                        }
                    }
                    host = <Label> {
                        padding: 0
                        draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: (ARCO_SIZE_META), line_spacing: 1.2 } }
                    }
                    // Through a relay: the round trip to the computer.
                    latency_box = <View> {
                        visible: false
                        width: Fit, height: Fit
                        latency = <Label> {
                            padding: 0
                            draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: (ARCO_SIZE_META), line_spacing: 1.2 } }
                        }
                    }
                }
                project_box = <View> {
                    width: Fit, height: Fit
                    spacing: 5
                    align: {y: 0.5}
                    <Icon> {
                        icon_walk: { width: 16, height: 16 }
                        draw_icon: { svg_file: dep("crate://self/resources/icons/folder.svg"), color: (ARCO_ICON) }
                    }
                    project = <Label> {
                        padding: 0
                        draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: (ARCO_SIZE_META), line_spacing: 1.2 } }
                    }
                }
                <View> { width: Fill, height: 1 }
                // While the computer is not reachable: Kettu's connection badge.
                link_badge = <View> {
                    visible: false
                    width: Fit, height: 22
                    padding: {left: 7, right: 8}
                    spacing: 6
                    align: {y: 0.5}
                    show_bg: true
                    draw_bg: {
                        color: (ARCO_PRESS)
                        fn pixel(self) -> vec4 {
                            let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                            sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.rect_size.y * 0.25);
                            sdf.fill(self.color);
                            return sdf.result;
                        }
                    }
                    badge_dot = <SignalDot> { width: 7, height: 7 }
                    badge_text = <Label> {
                        padding: 0
                        draw_text: { color: (ARCO_MUTED), text_style: <ArcoStrong> { font_size: 8.6 } }
                    }
                }
                // While it is: the tightest plan limit and how full the context is.
                meters = <View> {
                    width: Fit, height: Fit
                    spacing: 8
                    align: {y: 0.5}
                    limit_box = <View> {
                        visible: false
                        width: Fit, height: Fit
                        spacing: 5
                        align: {y: 0.5}
                        limit_ring = <LimitRing> {}
                        <View> {
                            width: Fit, height: Fit
                            spacing: 3
                            align: {y: 0.5}
                            limit_window = <Label> {
                                padding: 0
                                draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: (ARCO_SIZE_META), line_spacing: 1.2 } }
                            }
                            limit_percent = <Label> {
                                padding: 0
                                draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: (ARCO_SIZE_META), line_spacing: 1.2 } }
                            }
                        }
                    }
                    context_box = <View> {
                        visible: false
                        width: Fit, height: Fit
                        spacing: 5
                        align: {y: 0.5}
                        context_pie = <ContextPie> {}
                        context_percent = <Label> {
                            padding: 0
                            draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: (ARCO_SIZE_META), line_spacing: 1.2 } }
                        }
                    }
                }
            }
        }
    }
}

/// How the tray shows the connection, like Kettu's signal dot and badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrayLink {
    #[default]
    Online,
    Connecting,
    Reconnecting,
    Offline,
    /// The computer refused this device.
    Refused,
}

impl TrayLink {
    pub fn of(link: &Link) -> Self {
        match link {
            Link::Ready => Self::Online,
            Link::Connecting { attempt: 0 } => Self::Connecting,
            Link::Connecting { .. } => Self::Reconnecting,
            Link::Offline { .. } => Self::Offline,
            Link::Rejected => Self::Refused,
        }
    }

    /// The badge's text, ink and fill, and the dot's colour.
    fn badge(self) -> (&'static str, u32, Vec4, u32) {
        match self {
            Self::Online => (
                tr!("在线", "Online"),
                style::GREEN,
                rgb(style::GREEN_SOFT),
                style::GREEN,
            ),
            Self::Connecting => (
                tr!("连接中…", "Connecting…"),
                style::BLUE,
                rgb(style::BLUE_SOFT),
                crate::style::BLUE,
            ),
            Self::Reconnecting => (
                tr!("重新连接中…", "Reconnecting…"),
                style::ORANGE_INK,
                rgb(style::ORANGE_SOFT),
                style::ORANGE_INK,
            ),
            Self::Offline => (
                tr!("离线", "Offline"),
                style::MUTED,
                rgba(0x000000, 0.06),
                style::MUTED,
            ),
            Self::Refused => (
                tr!("已拒绝", "Refused"),
                style::RED,
                rgb(style::RED_SOFT),
                style::RED,
            ),
        }
    }
}

/// What the tray's footer shows: the computer and, through a relay, the round trip to it, the
/// project, and on the right the connection badge, or the tightest plan limit and how full the
/// context is.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TrayFooter {
    pub host: String,
    /// The round trip to the computer in whole milliseconds, given on a relay route.
    pub latency_ms: Option<u64>,
    pub project: Option<String>,
    pub link: TrayLink,
    pub limit: Option<LimitMeter>,
    /// Percent of the model's context in use.
    pub context: Option<u32>,
}

impl TrayFooter {
    /// The round trip the footer shows: only while the computer is online.
    fn shown_latency(&self) -> Option<u64> {
        self.latency_ms.filter(|_| self.link == TrayLink::Online)
    }
}

/// The most columns of the computer's and the project's names in the footer.
const HOST_COLUMNS: usize = 12;
const PROJECT_COLUMNS: usize = 14;
/// Units of the footer that are not its content: the tray's inset and its and the footer's
/// padding. Then the room between the footer's parts, the computer's mark with its signal and
/// the folder (each with the gap to its name), a meter's mark with its gap, and the connection
/// badge's padding, dot and gap.
const FOOTER_CHROME: f64 = 44.0;
const FOOTER_SPACING: f64 = 10.0;
const HOST_MARK: f64 = 22.0;
const PROJECT_MARK: f64 = 20.0;
const METER_MARK: f64 = 20.0;
const BADGE_CHROME: f64 = 28.0;
/// `ARCO_SIZE_META`, the footer's text, and the badge's.
const META_PT: f64 = 9.0;
const BADGE_PT: f64 = 8.6;
/// The tray's width before it is first laid out.
const FALLBACK_TRAY_WIDTH: f64 = 360.0;

/// The tray around the composer. It folds its footer while the soft keyboard is up, so the
/// conversation keeps the room.
#[derive(Live, Widget)]
pub struct ComposerTray {
    #[deref]
    view: View,
    #[rust]
    folded: bool,
    /// The footer as last applied.
    #[rust]
    footer: Option<TrayFooter>,
    /// The tray's width, rounded, that the names in [`Self::footer`] were last fitted to.
    #[rust]
    names_fit: Option<i64>,
}

impl LiveHook for ComposerTray {
    fn after_apply(&mut self, cx: &mut Cx, apply: &mut Apply, _: usize, _: &[LiveNode]) {
        if matches!(apply.from, ApplyFrom::UpdateFromDoc { .. }) {
            self.footer = None;
            self.names_fit = None;
            if self.folded {
                self.folded = false;
                self.fold(cx, true);
            }
        }
    }
}

impl Widget for ComposerTray {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        if let Event::VirtualKeyboard(keyboard) = event {
            let folded = matches!(
                keyboard,
                VirtualKeyboardEvent::WillShow { .. } | VirtualKeyboardEvent::DidShow { .. }
            );
            self.fold(cx, folded);
        }
        self.view.handle_event(cx, event, scope);
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let width = cx.peek_walk_turtle(walk).size.x;
        self.fit_names(cx, width);
        self.view.draw_walk(cx, scope, walk)
    }
}

impl ComposerTray {
    /// Shortens the computer's and the project's names to the room the rest of the footer
    /// leaves at the tray's `width`, only when the footer or the width changed.
    fn fit_names(&mut self, cx: &mut Cx, width: f64) {
        let width = if width > 1.0 {
            width
        } else {
            FALLBACK_TRAY_WIDTH
        };
        let key = width.round() as i64;
        if self.names_fit == Some(key) {
            return;
        }
        let Some(footer) = self.footer.as_ref() else {
            return;
        };
        let (host_columns, project_columns, latency) = name_columns(width, footer);
        self.view(ids!(footer.latency_box)).set_visible(cx, latency);
        style::set_label(
            cx,
            &self.label(ids!(footer.host)),
            &text::one_line(&footer.host, host_columns),
        );
        if let Some(project) = &footer.project {
            style::set_label(
                cx,
                &self.label(ids!(footer.project)),
                &text::one_line(project, project_columns),
            );
        }
        self.names_fit = Some(key);
    }

    fn fold(&mut self, cx: &mut Cx, folded: bool) {
        if self.folded == folded {
            return;
        }
        self.folded = folded;
        self.view(ids!(footer)).set_visible(cx, !folded);
        self.redraw(cx);
    }

    /// Shows `footer`, setting only what changed since it was last shown. The names follow when
    /// the tray draws, fitted to its width.
    pub fn set_footer(&mut self, cx: &mut Cx, footer: TrayFooter) {
        if self.footer.as_ref() == Some(&footer) {
            return;
        }
        self.names_fit = None;
        self.view(ids!(footer.project_box))
            .set_visible(cx, footer.project.is_some());
        let latency = footer.shown_latency();
        if let Some(ms) = latency {
            style::set_label(cx, &self.label(ids!(footer.latency)), &latency_label(ms));
        }
        let online = footer.link == TrayLink::Online;
        let old_link = self.footer.as_ref().map(|old| old.link);
        if old_link != Some(footer.link) {
            let (text, ink, fill, dot) = footer.link.badge();
            let hollow = if footer.link == TrayLink::Offline {
                1.0
            } else {
                0.0
            };
            let dot = rgb(dot);
            for id in [ids!(footer.signal), ids!(footer.badge_dot)] {
                self.view(id)
                    .apply_over(cx, live! { draw_bg: { color: (dot), hollow: (hollow) } });
            }
            let badge = self.view(ids!(footer.link_badge));
            badge.apply_over(cx, live! { draw_bg: { color: (fill) } });
            let label = self.label(ids!(footer.badge_text));
            let ink = rgb(ink);
            label.apply_over(cx, live! { draw_text: { color: (ink) } });
            style::set_label(cx, &label, text);
        }
        self.view(ids!(footer.link_badge)).set_visible(cx, !online);
        self.view(ids!(footer.meters)).set_visible(cx, online);
        self.view(ids!(footer.limit_box))
            .set_visible(cx, footer.limit.is_some());
        if let Some(limit) = &footer.limit {
            style::set_label(cx, &self.label(ids!(footer.limit_window)), &limit.window);
            style::set_label(
                cx,
                &self.label(ids!(footer.limit_percent)),
                &limit.text(),
            );
            let share = limit.share();
            let tone = style::limit_tone(limit.percent);
            self.view(ids!(footer.limit_ring))
                .apply_over(cx, live! { draw_bg: { share: (share), tone: (tone) } });
        }
        self.view(ids!(footer.context_box))
            .set_visible(cx, footer.context.is_some());
        if let Some(percent) = footer.context {
            style::set_label(
                cx,
                &self.label(ids!(footer.context_percent)),
                &format!("{percent}%"),
            );
            let share = percent as f64 / 100.0;
            let tone = style::context_tone(percent);
            self.view(ids!(footer.context_pie))
                .apply_over(cx, live! { draw_bg: { share: (share), tone: (tone) } });
        }
        self.footer = Some(footer);
    }
}

/// A round trip the way Kettu writes one: whole milliseconds, and "<1 ms" below one.
pub fn latency_text(ms: u64) -> String {
    if ms == 0 {
        tr!("<1 ms", "<1 ms").to_owned()
    } else {
        trf!("{} ms", "{} ms", ms)
    }
}

/// The round trip after the computer's name in the footer.
fn latency_label(ms: u64) -> String {
    format!("· {}", latency_text(ms))
}

/// Columns of the computer's and the project's names that fit in a tray `width` units wide
/// beside the footer's other parts: the round trip, the badge or the meters.
fn name_columns(width: f64, footer: &TrayFooter) -> (usize, usize, bool) {
    let meta = column_width(META_PT);
    // The computer, the filler, and the badge or the meters, with the room between them.
    let mut taken = FOOTER_CHROME + HOST_MARK + 2.0 * FOOTER_SPACING;

    if footer.project.is_some() {
        taken += FOOTER_SPACING + PROJECT_MARK;
    }
    if footer.link == TrayLink::Online {
        if let Some(limit) = &footer.limit {
            let columns = columns_of(&limit.window) + 1 + columns_of(&limit.text());
            taken += METER_MARK + columns as f64 * meta;
        }
        if let Some(percent) = footer.context {
            taken += METER_MARK + percent_columns(percent) as f64 * meta;
        }
        if footer.limit.is_some() && footer.context.is_some() {
            taken += 8.0;
        }
    } else {
        taken += BADGE_CHROME + columns_of(footer.link.badge().0) as f64 * column_width(BADGE_PT);
    }
    let host = columns_of(&footer.host).min(HOST_COLUMNS);
    let project = footer
        .project
        .as_deref()
        .map_or(0, |project| columns_of(project).min(PROJECT_COLUMNS));
    // Keep the host and project identifiable before spending space on latency.
    let latency = footer.shown_latency().is_some_and(|ms| {
        let cost = 5.0 + columns_of(&latency_label(ms)) as f64 * meta;
        if text::columns(width - taken - cost, META_PT) < host.min(4) + project.min(4) {
            return false;
        }
        taken += cost;
        true
    });
    let (host, project) = share_columns(text::columns(width - taken, META_PT), host, project);
    (host, project, latency)
}

/// Shares `room` columns between the computer's name, which asks for `host`, and the project's,
/// which asks for `project`. When both do not fit, each keeps half, or what it asks for if that
/// is less and the other takes the rest.
fn share_columns(room: usize, host: usize, project: usize) -> (usize, usize) {
    if host + project <= room {
        return (host, project);
    }
    let host_half = room.div_ceil(2);
    if host <= host_half {
        return (host, room - host);
    }
    let project_half = room - host_half;
    if project <= project_half {
        return (room - project, project);
    }
    (host_half, project_half)
}

/// Columns of "`percent`%".
fn percent_columns(percent: u32) -> usize {
    percent
        .checked_ilog10()
        .map_or(1, |digits| digits as usize + 1)
        + 1
}

impl ComposerTrayRef {
    /// See [`ComposerTray::set_footer`].
    pub fn set_footer(&self, cx: &mut Cx, footer: TrayFooter) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.set_footer(cx, footer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tray_names_each_connection_state() {
        assert_eq!(TrayLink::of(&Link::Ready), TrayLink::Online);
        assert_eq!(
            TrayLink::of(&Link::Connecting { attempt: 0 }),
            TrayLink::Connecting
        );
        assert_eq!(
            TrayLink::of(&Link::Connecting { attempt: 3 }),
            TrayLink::Reconnecting
        );
        assert_eq!(
            TrayLink::of(&Link::Offline { reason: "x".into() }),
            TrayLink::Offline
        );
        assert_eq!(TrayLink::of(&Link::Rejected), TrayLink::Refused);
    }

    #[test]
    fn the_footer_names_give_way_to_the_round_trip_and_the_meters() {
        let footer = TrayFooter {
            host: "workstation-at-home".into(),
            latency_ms: None,
            project: Some("arco-mobile-redesign".into()),
            link: TrayLink::Online,
            limit: None,
            context: None,
        };
        assert_eq!(
            name_columns(600.0, &footer),
            (HOST_COLUMNS, PROJECT_COLUMNS, false)
        );
        // A narrow phone with the slowest round trip and both meters full keeps a few columns.
        let busy = TrayFooter {
            latency_ms: Some(142),
            limit: Some(LimitMeter {
                window: "5h".into(),
                percent: 100,
                left: false,
            }),
            context: Some(100),
            ..footer.clone()
        };
        let (host, project, latency) = name_columns(320.0, &busy);
        assert!(host >= 4 && project >= 4 && !latency);
        assert!(name_columns(400.0, &busy).2);
        assert_eq!(latency_label(142), "· 142 ms");
        // The round trip shows only while the computer is online.
        let offline = TrayFooter {
            link: TrayLink::Offline,
            ..busy
        };
        assert_eq!(offline.shown_latency(), None);
        assert_eq!(share_columns(30, 12, 14), (12, 14));
        assert_eq!(share_columns(10, 3, 14), (3, 7));
        assert_eq!(share_columns(10, 12, 2), (8, 2));
        assert_eq!(share_columns(9, 12, 14), (5, 4));
        assert_eq!(share_columns(9, 12, 0), (9, 0));
        assert_eq!((percent_columns(0), percent_columns(100)), (2, 4));
    }
}
