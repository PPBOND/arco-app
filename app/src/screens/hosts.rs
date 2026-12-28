//! The first screen: the computers this phone paired with, their state, and adding another.

use arco_mobile_core::{hosts::HostRecord, relay, session::Link, tr, trf};
use makepad_widgets::*;
use std::collections::HashMap;

use crate::{
    kit::agent_mark::AgentMarkWidgetRefExt,
    state::{AppAction, AppState},
    style::{self, set_label},
};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::kit::agent_mark::*;
    use crate::screens::threads::*;

    // The page is a night sky in both appearances, so its colors are its own.
    NightIcon = <GlassButton> {
        draw_icon: { color: #FFFFFF, color_hover: #FFFFFF, color_focus: #FFFFFF, color_down: #FFFFFF }
        draw_bg: {
            glass: #x2A3C66A8
            glass_on: #FFFFFF26
            rim: #FFFFFF38
            shadow: #x00000040
        }
    }

    // A button inside a card of the page: no disc until it is pressed.
    NightMore = <NightIcon> {
        icon_walk: { width: 24, height: 24 }
        draw_icon: { color: #xD5E2FF }
        draw_bg: { glass: #00000000, rim: #00000000, shadow: #00000000 }
    }

    // Glass over the sky, with a bright rim. Rows of one card join as in `GroupRow`.
    NightRow = <TapGroupRow> {
        draw_bg: {
            corner: 22.0
            color: #x1A2A50B0
            pressed: #x34497CC8
            line: #FFFFFF26
            uniform rim: #FFFFFF30
            fn pixel(self) -> vec4 {
                let size = self.rect_size;
                let p = self.pos * size;
                let px = self.px_size(p);
                let above = self.corner * 3.0 * (1.0 - self.first);
                let below = self.corner * 3.0 * (1.0 - self.last);
                let edge = self.shape(p + vec2(0.0, above), size + vec2(0.0, above + below), self.corner);
                let inside = clamp(0.5 - edge / px, 0.0, 1.0);
                let fill = mix(self.color, self.pressed, self.down);
                let part = step(size.y - px, p.y) * step(self.inset, p.x) * (1.0 - self.last) * self.line.w;
                let bright = max(clamp(1.0 - abs(edge + 0.6) / 0.7, 0.0, 1.0) * self.rim.w, part);
                let a = fill.w * (1.0 - bright) + bright;
                return vec4((fill.xyz * fill.w * (1.0 - bright) + vec3(bright, bright, bright)) * inside, a * inside);
            }
        }
    }

    HostRow = <NightRow> {
        margin: {bottom: 10}
        padding: {left: 14, right: 8, top: 14, bottom: 14}
        spacing: 13
        tile = <SymbolTile> {
            width: 46, height: 46
            draw_bg: { color: #x3D7BFF, corner: 12.5 }
            icon = {
                icon_walk: { width: 29, height: 29 }
                draw_icon: { svg_file: dep("crate://self/resources/icons/computer.svg") }
            }
        }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 2
            label = <LineText> { draw_text: { color: #FFFFFF, text_style: <ArcoStrong> { font_size: (ARCO_SIZE_HEAD) } } }
            <View> {
                width: Fill, height: Fit
                spacing: 6
                align: {y: 0.5}
                dot = <Dot> { width: 7, height: 7 }
                status = <LineText> { draw_text: { color: #xE3ECFF, text_style: { font_size: (ARCO_SIZE_FACTS) } } }
            }
            route = <LineText> { draw_text: { color: #xAEBEDF, text_style: { font_size: (ARCO_SIZE_META) } } }
        }
        remove = <NightMore> {
            enable_long_press: true
            draw_icon: { svg_file: dep("crate://self/resources/icons/more.svg") }
        }
    }

    pub HostsScreen = {{HostsScreen}} {
        width: Fill, height: Fill
        flow: Overlay
        show_bg: true
        draw_bg: { color: #x050A18 }
        <Image> { width: Fill, height: Fill, fit: Stretch, source: dep("crate://self/resources/orbit.png") }
        <View> {
            width: Fill, height: Fill
            flow: Down
            sky = <View> {
                width: Fill, height: 228
                flow: Down
                padding: {left: 20, right: 12, top: 4}
                <View> {
                    width: Fill, height: 48
                    spacing: 9
                    align: {y: 0.5}
                    <Image> { width: 32, height: 32, source: dep("crate://self/resources/arco.png") }
                    <Label> { width: Fill, padding: 0, text: "Arco", draw_text: { color: #FFFFFF, text_style: <ArcoStrong> { font_size: (ARCO_SIZE_TITLE) } } }
                    scan = <NightIcon> { draw_icon: { svg_file: dep("crate://self/resources/icons/scan.svg") } }
                }
                title = <Label> {
                    margin: {top: 18, bottom: 5}
                    padding: 0
                    draw_text: { color: #FFFFFF, text_style: <ArcoStrong> { font_size: 25.5 } }
                }
                subtitle = <Label> { padding: 0, flow: Right, draw_text: { color: #xC9D8FF, text_style: <ArcoRegular> { font_size: (ARCO_SIZE_PILL) } } }
            }
            list = <PortalList> {
                width: Fill, height: Fill
                max_pull_down: 0.0
                scroll_bar: { bar_size: 0.0 }
                Row = <HostRow> {}
                Heading = <View> {
                    width: Fill, height: Fit
                    padding: {left: 22, right: 18, top: 16, bottom: 10}
                    cursor: Hand
                    align: {y: 0.5}
                    heading = <LineText> { draw_text: { color: #FFFFFF, text_style: <ArcoStrong> { font_size: (ARCO_SIZE_HEAD) } } }
                    all = <Label> { padding: 0, draw_text: { color: #x9DC4FF, text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SUB) } } }
                    <ChevronMark> { draw_icon: { color: #x9DC4FF } }
                }
                Chat = <NightRow> {
                    padding: {left: 14, right: 16, top: 11, bottom: 11}
                    draw_bg: { inset: 52.0 }
                    mark = <AgentLogo> { width: 26, height: 26, night: true }
                    <View> {
                        width: Fill, height: Fit
                        flow: Down, spacing: 1
                        name = <LineText> { draw_text: { color: #FFFFFF, text_style: { font_size: (ARCO_SIZE_PILL) } } }
                        project = <LineText> { draw_text: { color: #xAEBEDF, text_style: { font_size: (ARCO_SIZE_META) } } }
                    }
                    time = <Label> { padding: 0, flow: Right, draw_text: { color: #xAEBEDF, text_style: <ArcoRegular> { font_size: (ARCO_SIZE_META) } } }
                }
                Empty = <NightRow> {
                    flow: Down, spacing: 8
                    padding: {left: 18, right: 18, top: 18, bottom: 20}
                    guide = <ArcoText> { width: Fill, draw_text: { color: #FFFFFF, text_style: <ArcoStrong> { font_size: (ARCO_SIZE_HEAD) } } }
                    steps = <ArcoText> { width: Fill, draw_text: { color: #xD0DCF7, text_style: { font_size: (ARCO_SIZE_PILL), line_spacing: 1.45 } } }
                }
            }
            <View> {
                width: Fill, height: Fit
                padding: {left: 16, right: 16, top: 12, bottom: 16}
                add = <ArcoButton> {
                    width: Fill, height: 52
                    draw_icon: { svg_file: dep("crate://self/resources/icons/add.svg") }
                    draw_bg: { base: #x2F7BFF, pressed: #x1F62DB }
                }
            }
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct HostsScreen {
    #[deref]
    view: View,
    #[rust]
    sky_height: i64,
    #[rust]
    shown: HashMap<usize, Target>,
}

enum Target {
    Host(String),
    All,
    Chat(String, String),
}

impl Widget for HostsScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let uid = self.widget_uid();
        if self.button(ids!(add)).clicked(actions) {
            cx.widget_action(uid, &scope.path, AppAction::AddHost);
        }
        if self.button(ids!(scan)).clicked(actions) {
            cx.widget_action(uid, &scope.path, AppAction::ScanNewHost);
        }
        let Some(state) = scope.data.get::<AppState>() else {
            return;
        };
        for (index, item) in self.portal_list(ids!(list)).items_with_actions(actions) {
            let tap = item
                .as_view()
                .finger_up(actions)
                .is_some_and(|up| up.was_tap());
            let intent = match self.shown.get(&index) {
                Some(Target::Host(id)) if item.button(ids!(remove)).clicked(actions) => {
                    AppAction::AskRemoveHost(id.clone())
                }
                Some(Target::Host(id)) if tap => AppAction::ConnectHost(id.clone()),
                Some(Target::All) if tap => AppAction::OpenOverview,
                Some(Target::Chat(host, id))
                    if tap && state.active.as_ref().is_some_and(|a| a.record.id == *host) =>
                {
                    AppAction::OpenThread(id.clone())
                }
                _ => continue,
            };
            cx.widget_action(uid, &scope.path, intent);
        }
    }
    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let list_uid = self.portal_list(ids!(list)).widget_uid();
        let h = cx.turtle().inner_rect().size.y;
        let height = (h * 0.40).min(260.).min((h - 206.).max(74.)).round() as i64;
        if height != self.sky_height {
            self.sky_height = height;
            let height = height as f64;
            self.view(ids!(sky)).apply_over(cx, live! {height:(height)});
            self.label(ids!(title)).set_visible(cx, height > 132.);
            self.label(ids!(subtitle)).set_visible(cx, height > 154.);
        }
        if let Some(state) = scope.data.get::<AppState>() {
            self.button(ids!(scan)).set_visible(cx, state.phone);
            let n = state.hosts.len();
            set_label(cx, &self.label(ids!(title)), tr!("我的电脑", "Computers"));
            let summary = if n == 0 {
                tr!(
                    "连接电脑，随时继续会话",
                    "Connect to continue your sessions"
                )
                .to_owned()
            } else {
                if state.is_ready() {
                    trf!("{n} 台电脑   ·   已连接", "{n} paired   ·   Connected")
                } else if n == 1 {
                    tr!("已配对 1 台电脑", "1 computer paired").to_owned()
                } else {
                    trf!("已配对 {n} 台电脑", "{n} computers paired")
                }
            };
            set_label(cx, &self.label(ids!(subtitle)), &summary);
            style::set_button(
                cx,
                &self.button(ids!(add)),
                tr!("添加电脑", "Add a computer"),
            );
        }
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() != list_uid {
                continue;
            }
            let Some(state) = scope.data.get::<AppState>() else {
                continue;
            };
            let list = widget.as_portal_list();
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            let recent = state
                .active
                .as_ref()
                .filter(|_| state.is_ready())
                .map(|a| a.session.recent.as_slice())
                .unwrap_or(&[]);
            let n = state.hosts.len();
            let extra = if n == 0 || recent.is_empty() {
                0
            } else {
                1 + recent.len().min(3)
            };
            self.shown.clear();
            list.set_item_range(cx, 0, n.max(1) + extra);
            while let Some(index) = list.next_visible_item(cx) {
                let row = if n == 0 && index == 0 {
                    let row = list.item(cx, index, live_id!(Empty));
                    set_label(
                        cx,
                        &row.label(ids!(guide)),
                        tr!("连接第一台电脑", "Pair your first computer"),
                    );
                    set_label(
                        cx,
                        &row.label(ids!(steps)),
                        tr!(
                            "在电脑上打开 Arco，进入「设置 → 远程访问」，选择「添加设备」。用手机扫描二维码，在两端核对配对码。",
                            "In Arco on your computer, open Settings → Remote access → Add device. Scan the QR code and verify the pairing code on both devices."
                        ),
                    );
                    row
                } else if let Some(host) = state.hosts.get(index) {
                    self.shown.insert(index, Target::Host(host.id.clone()));
                    let row = list.item(cx, index, live_id!(Row));
                    set_label(cx, &row.label(ids!(label)), &host.label);
                    let (status, color) = host_state(state, host);
                    set_label(cx, &row.label(ids!(status)), &status);
                    set_label(cx, &row.label(ids!(route)), &route_text(host));
                    row.view(ids!(dot))
                        .apply_over(cx, live! {draw_bg:{color:(color)}});
                    row
                } else if index == n && extra > 0 {
                    self.shown.insert(index, Target::All);
                    let row = list.item(cx, index, live_id!(Heading));
                    set_label(cx, &row.label(ids!(heading)), tr!("继续会话", "Continue"));
                    set_label(cx, &row.label(ids!(all)), tr!("全部会话", "All chats"));
                    row
                } else if index > n && index < n + extra {
                    let Some(active) = state.active.as_ref() else {
                        continue;
                    };
                    let t = &recent[index - n - 1];
                    self.shown
                        .insert(index, Target::Chat(active.record.id.clone(), t.id.clone()));
                    let row = list.item(cx, index, live_id!(Chat));
                    let title = if t.title.trim().is_empty() {
                        tr!("未命名会话", "Untitled")
                    } else {
                        &t.title
                    };
                    let project = t
                        .cwd
                        .as_deref()
                        .map(crate::app::project_name)
                        .unwrap_or(t.agent_id.as_str());
                    row.agent_mark(ids!(mark)).set(cx, &t.agent_id);
                    set_label(cx, &row.label(ids!(name)), &crate::text::flat(title));
                    set_label(cx, &row.label(ids!(project)), project);
                    set_label(cx, &row.label(ids!(time)), &super::short_ago(t.updated_at));
                    style::place_in_group(cx, &row, index == n + 1, index + 1 == n + extra);
                    row
                } else {
                    continue;
                };
                row.draw_all(cx, &mut Scope::empty());
            }
        }
        DrawStep::done()
    }
}

/// How the phone reaches the computer.
pub fn route_text(host: &HostRecord) -> String {
    if host.relay.is_some() {
        let origin = host.origin.to_string();
        return trf!(
            "经中继 · {}",
            "Through relay · {}",
            relay::relay_address(&origin)
        );
    }
    if host.origin.is_insecure() {
        trf!("局域网 · {}", "Local network · {}", host.origin.authority())
    } else {
        trf!("直连 · {}", "Direct · {}", host.origin.authority())
    }
}

/// What the card says about one computer, and the color of its dot.
fn host_state(state: &AppState, host: &HostRecord) -> (String, Vec4) {
    let active = state
        .active
        .as_ref()
        .filter(|active| active.record.id == host.id);
    if let Some(active) = active {
        return match active.session.link() {
            Link::Ready => (
                tr!("已连接", "Connected").to_owned(),
                rgb(crate::style::GREEN),
            ),
            Link::Connecting { .. } => (
                tr!("连接中", "Connecting").to_owned(),
                rgb(crate::style::BLUE),
            ),
            Link::Offline { .. } => (tr!("离线", "Offline").to_owned(), rgb(crate::style::GRAY)),
            Link::Rejected => (tr!("被拒绝", "Refused").to_owned(), rgb(crate::style::RED)),
        };
    }
    if host.is_pending() {
        return (
            tr!("待确认", "Waiting").to_owned(),
            rgb(crate::style::ORANGE),
        );
    }
    let text = match host.last_connected_at {
        Some(at) => super::ago(at),
        None => tr!("未连接过", "Never connected").to_owned(),
    };
    (text, rgb(crate::style::GRAY))
}

pub fn rgb(hex: u32) -> Vec4 {
    crate::style::rgb(hex)
}
