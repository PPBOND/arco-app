//! The first screen: the computers this phone paired with, their state, and adding another.

use arco_mobile_core::{hosts::HostRecord, relay, session::Link, tr, trf};
use makepad_widgets::*;
use std::collections::HashMap;

use crate::{
    state::{AppAction, AppState},
    style::{self, set_label},
};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    NightIcon = <GlassButton> {
        draw_icon: { color: #FFFFFF, color_hover: #FFFFFF, color_focus: #FFFFFF, color_down: #B4D8FF }
        draw_bg: {
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, 19.);
                sdf.fill_keep(mix(#182742A8, #395690CE, self.down));
                sdf.stroke(#C5DAFF45, 0.75);
                return sdf.result;
            }
        }
    }

    HostRow = <RoundedView> {
        width: Fill, height: 76
        margin: {left: 18, right: 18, bottom: 10}
        padding: {left: 14, right: 6}
        cursor: Hand
        spacing: 10, align: {y: 0.5}
        draw_bg: {color: #142342D9, border_size: 1., border_color: #8ABDFF57, border_radius: 10.}
        <RoundedView> {
            width: 40, height: 40
            align: {x:0.5, y:0.5}
            draw_bg: {color: #6399FF30, border_radius: 7.}
            <Icon> {
                icon_walk: {width: 24, height: Fit}
                draw_icon: {svg_file: dep("crate://self/resources/icons/computer.svg"), color: #ACD8FF}
            }
        }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 2
            label = <Label> {
                width: Fill, padding: 0, flow: Right
                draw_text: {color: #FFFFFF, text_style: <ConversationStrong> {font_size: 12.5}}
            }
            <View> {
                width: Fill, height: Fit, spacing: 6
                align: {y: 0.5}
                dot = <Dot> {width: 6, height: 6}
                status = <Label> {width: Fill, padding: 0, flow: Right, draw_text: {color: #DEE9FA, text_style: <ConversationBody> {font_size: 9.25}}}
            }
            route = <Label> {
                width: Fill, padding: 0, flow: Right
                draw_text: {color: #B9CAE5, text_style: <ConversationBody> {font_size: 9.25}}
            }
        }
        remove = <GlassButton> {
            enable_long_press: true
            draw_icon: {svg_file: dep("crate://self/resources/icons/more.svg"), color: #BFD3F3, color_hover: #FFFFFF, color_down: #FFFFFF}
            icon_walk: { width: 16, height: Fit }
        }
    }
    pub HostsScreen = {{HostsScreen}} {
        width: Fill, height: Fill
        flow: Overlay
        show_bg: true, draw_bg: {color: #050A18}
        <Image> { width: Fill, height: Fill, fit: Stretch, source: dep("crate://self/resources/orbit.png") }
        <View> {
            width: Fill, height: Fill
            flow: Down
            sky = <View> {
                width: Fill, height: 228
                flow: Down
                padding: {left: 21, right: 16, top: 12}
                <View> {
                    width: Fill, height: 48
                    spacing: 9, align: {y: 0.5}
                    <Image> { width: 32, height: 32, source: dep("crate://self/resources/arco.png") }
                    <Label> {text:"Arco", padding: 0, draw_text: { color: #FFFFFF, text_style: <THEME_FONT_BOLD> {font_size: 15.5} } }
                    <View> { width: Fill, height: 1 }
                    scan = <NightIcon> { draw_icon: { svg_file: dep("crate://self/resources/icons/scan.svg") } }
                }
                title = <Label> {
                    margin: {top: 16, bottom: 6}
                    padding: 0
                    draw_text: {color: #FFFFFF, text_style: <THEME_FONT_BOLD> {font_size: 24.0}}
                }
                subtitle = <Label> {padding: 0, flow: Right, draw_text: {color: #C5DCFF, text_style: <THEME_FONT_REGULAR> {font_size: 10.0}}}
            }
            list = <PortalList> {
                width: Fill, height: Fill
                max_pull_down: 0.0
                scroll_bar: { bar_size: 0.0 }
                Row = <HostRow> {}
                Heading = <View> {
                    width: Fill, height: 48
                    padding: {left: 22, right: 22}
                    cursor: Hand, align: {y: 0.5}
                    heading = <Label> {padding: 0, draw_text: {color: #FFFFFF, text_style: <THEME_FONT_BOLD> {font_size: 12.0}}}
                    <View> {width: Fill, height: 1}
                    all = <Label> {padding: 0, draw_text: {color: #9DCBFF, text_style: <THEME_FONT_REGULAR> {font_size: 10.0}}}
                    <Icon> { icon_walk: {width: Fit, height: 10, margin:{left:6}} draw_icon: {svg_file: dep("crate://self/resources/icons/next.svg"),color: #9DCBFF} }
                }
                Chat = <View> {
                    width: Fill, height: 61, spacing: 12
                    padding: {left: 22,right: 22}
                    align: {y: 0.5}, cursor: Hand
                    <RoundedView> {
                        width: 34, height: 34, align: {x:0.5,y:0.5}
                        draw_bg: {color: #B0C9FF18, border_radius: 6.}
                        <Icon> {icon_walk: {width:17,height:Fit} draw_icon: {svg_file: dep("crate://self/resources/icons/nav-chats.svg"),color: #B3CFFD}}
                    }
                    <View> {
                        width: Fill, height: Fit, flow: Down, spacing: 4
                        name = <Label> {padding: 0, flow: Right, draw_text: {color: #F2F6FF, text_style: <THEME_FONT_BOLD> {font_size: 11.3}}}
                        project = <Label> {padding: 0, flow: Right, draw_text: {color: #98AECC, text_style: <THEME_FONT_REGULAR> {font_size: 9.4}}}
                    }
                    time = <Label> {padding: 0, flow: Right, draw_text: {color: #ABBFE0, text_style: <THEME_FONT_REGULAR> {font_size: 9.2}}}
                }
                Empty = <RoundedView> {
                    width: Fill, height: Fit, flow: Down, spacing: 12
                    margin: {left:18,right:18}
                    padding: 18
                    draw_bg: {color: #0F1D39DD,border_radius: 10.,border_size: 1.,border_color: #A9C6FF3B}
                    guide = <StrongText> { width: Fill, draw_text: {color: #FFFFFF} }
                    steps = <ArcoText> { width: Fill, draw_text: {color: #C1D0ED, text_style:{font_size: 10.5,line_spacing:1.5}} }
                }
            }
            <View> {
                width: Fill, height: Fit
                padding: {left: 20, right: 20, top: 12, bottom: 20}
                add = <ArcoButton> {
                    width: Fill, height: 50
                    draw_icon: { svg_file: dep("crate://self/resources/icons/add.svg") }
                    draw_bg: {
                        fn pixel(self) -> vec4 {
                            let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                            sdf.box(0.5,0.5,self.rect_size.x-1.,self.rect_size.y-1.,8.5);
                            sdf.fill_keep(mix(mix(#x284EAE,#5440A3,self.pos.x),#243C88,self.down));
                            sdf.stroke(#CFE4FF61,0.9);
                            return sdf.result;
                        }
                    }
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
            let width = cx.turtle().inner_rect().size.x;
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
                    let cols = crate::text::columns(width - 161., 9.25);
                    set_label(
                        cx,
                        &row.label(ids!(label)),
                        &crate::text::one_line(
                            &host.label,
                            crate::text::columns(width - 152., 12.5),
                        ),
                    );
                    let (status, color) = host_state(state, host);
                    set_label(cx, &row.label(ids!(status)), &crate::text::one_line(&status, cols));
                    let route = crate::text::one_line(&route_text(host), cols);
                    set_label(cx, &row.label(ids!(route)), &route);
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
                    set_label(
                        cx,
                        &row.label(ids!(name)),
                        &crate::text::one_line(title, crate::text::columns(width - 144., 11.3)),
                    );
                    set_label(
                        cx,
                        &row.label(ids!(project)),
                        &crate::text::one_line(project, crate::text::columns(width - 144., 9.4)),
                    );
                    set_label(cx, &row.label(ids!(time)), &super::short_ago(t.updated_at));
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
            Link::Ready => (tr!("已连接", "Connected").to_owned(), rgb(0x22A06B)),
            Link::Connecting { .. } => (tr!("连接中", "Connecting").to_owned(), rgb(0x0060E2)),
            Link::Offline { .. } => (tr!("离线", "Offline").to_owned(), rgb(0x9A9A9A)),
            Link::Rejected => (tr!("被拒绝", "Refused").to_owned(), rgb(0xDC3F3A)),
        };
    }
    if host.is_pending() {
        return (tr!("待确认", "Waiting").to_owned(), rgb(0xF2581B));
    }
    let text = match host.last_connected_at {
        Some(at) => super::ago(at),
        None => tr!("未连接过", "Never connected").to_owned(),
    };
    (text, rgb(0x9A9A9A))
}

pub fn rgb(hex: u32) -> Vec4 {
    let channel = |shift: u32| ((hex >> shift) & 0xFF) as f32 / 255.0;
    vec4(channel(16), channel(8), channel(0), 1.0)
}
