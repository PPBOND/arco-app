//! The first screen: the computers this phone paired with, their state, and adding another.

use arco_mobile_core::{hosts::HostRecord, relay, session::Link, tr, trf};
use makepad_widgets::*;

use crate::{
    state::{AppAction, AppState},
    style::{self, set_label},
};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    StepRow = <View> {
        width: Fill, height: Fit
        spacing: 10
        number = <View> {
            width: 24, height: 24
            align: {x: 0.5, y: 0.5}
            show_bg: true
            draw_bg: {
                color: (ARCO_ACCENT_SOFT)
                fn pixel(self) -> vec4 {
                    let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                    sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, self.rect_size.x * 0.5);
                    sdf.fill(self.color);
                    return sdf.result;
                }
            }
            text = <ArcoText> {
                draw_text: { color: (ARCO_ACCENT), text_style: <THEME_FONT_BOLD> { font_size: 9.0 } }
            }
        }
        text = <ArcoText> {
            width: Fill
            draw_text: { text_style: <THEME_FONT_REGULAR> { font_size: 10.0 } }
        }
    }

    HostRow = <ListRow> {
        flow: Right, spacing: 12
        align: {y: 0.5}
        badge = <IconBadge> {
            icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/computer.svg") } }
        }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 3
            label = <StrongText> { width: Fill, flow: Right }
            route = <MutedText> { width: Fill, flow: Right }
        }
        state = <View> {
            width: Fit, height: Fit
            spacing: 5
            align: {y: 0.5}
            dot = <Dot> {}
            status = <SmallText> { draw_text: { color: (ARCO_MUTED) } }
        }
        remove = <PlainIconButton> {
            draw_icon: { svg_file: dep("crate://self/resources/icons/more.svg") }
        }
    }

    pub HostsScreen = {{HostsScreen}} {
        width: Fill, height: Fill
        flow: Down
        top = <View> {
            width: Fill, height: Fit
            padding: {left: 20, right: 14, top: 14, bottom: 0}
            spacing: 10
            align: {y: 0.5}
            logo = <Image> {
                width: 36, height: 36
                source: dep("crate://self/resources/arco.png")
            }
            <View> {
                width: Fill, height: Fit
                flow: Down, spacing: 1
                <TitleText> { text: "Arco" }
                tagline = <MutedText> { width: Fill, flow: Right }
            }
            scan = <IconButton> {
                draw_icon: { svg_file: dep("crate://self/resources/icons/scan.svg") }
            }
        }
        hero = <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 8
            padding: {left: 22, right: 22, top: 22, bottom: 2}
            title = <LargeTitle> {}
            summary = <View> {
                width: Fill, height: Fit
                spacing: 6
                align: {y: 0.5}
                dot = <Dot> {}
                text = <MutedText> { width: Fill }
            }
        }
        section = <SectionTitle> {}
        empty = <View> {
            visible: false
            width: Fill, height: Fit
            padding: {left: 14, right: 14, top: 4}
            <Card> {
                padding: 20, spacing: 14
                <IconBadge> {
                    width: 48, height: 48
                    icon = {
                        icon_walk: { width: 24, height: 24 }
                        draw_icon: { svg_file: dep("crate://self/resources/icons/computer.svg") }
                    }
                }
                empty_title = <StrongText> { width: Fill }
                empty_body = <MutedText> { width: Fill }
                step1 = <StepRow> {}
                step2 = <StepRow> {}
                step3 = <StepRow> {}
            }
        }
        list = <PortalList> {
            width: Fill, height: Fill
            Row = <HostRow> {}
        }
        <View> {
            width: Fill, height: Fit
            padding: {left: 16, right: 16, top: 8, bottom: 16}
            add = <ArcoButton> {
                width: Fill
                draw_icon: { svg_file: dep("crate://self/resources/icons/add.svg") }
            }
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct HostsScreen {
    #[deref]
    view: View,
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
        let list = self.portal_list(ids!(list));
        let mut intents = Vec::new();
        for (index, item) in list.items_with_actions(actions) {
            let Some(host) = state.hosts.get(index) else {
                continue;
            };
            if item.button(ids!(remove)).clicked(actions) {
                intents.push(AppAction::AskRemoveHost(host.id.clone()));
            } else if item
                .as_view()
                .finger_up(actions)
                .is_some_and(|up| up.was_tap())
            {
                intents.push(AppAction::ConnectHost(host.id.clone()));
            }
        }
        for intent in intents {
            cx.widget_action(uid, &scope.path, intent);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let list_uid = self.portal_list(ids!(list)).widget_uid();
        if let Some(state) = scope.data.get::<AppState>() {
            self.fill_static(cx, state);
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
            list.set_item_range(cx, 0, state.hosts.len());
            while let Some(index) = list.next_visible_item(cx) {
                let Some(host) = state.hosts.get(index) else {
                    continue;
                };
                let row = list.item(cx, index, live_id!(Row));
                set_label(cx, &row.label(ids!(label)), &host.label);
                set_label(cx, &row.label(ids!(route)), &route_text(host));
                let (status, color) = host_state(state, host);
                set_label(cx, &row.label(ids!(status)), &status);
                row.view(ids!(dot))
                    .apply_over(cx, live! { draw_bg: { color: (color) } });
                row.draw_all(cx, &mut Scope::empty());
            }
        }
        DrawStep::done()
    }
}

impl HostsScreen {
    fn fill_static(&mut self, cx: &mut Cx2d, state: &AppState) {
        set_label(
            cx,
            &self.label(ids!(tagline)),
            tr!(
                "在手机上继续电脑上的智能体会话",
                "Your coding agents, from your phone"
            ),
        );
        set_label(
            cx,
            &self.label(ids!(hero.title)),
            tr!("我的电脑", "Computers"),
        );
        let connected = state
            .active
            .as_ref()
            .filter(|active| active.session.link() == &Link::Ready);
        let (summary, color) = match (state.hosts.len(), connected) {
            (0, _) => (
                tr!("还没有配对的电脑", "No computer paired yet").to_owned(),
                rgb(0x9A9A9A),
            ),
            (count, Some(active)) => (
                trf!(
                    "{count} 台电脑 · 已连接 {}",
                    "{count} computer(s) · connected to {}",
                    active.record.label
                ),
                rgb(0x22A06B),
            ),
            (count, None) => (trf!("{count} 台电脑", "{count} computer(s)"), rgb(0x9A9A9A)),
        };
        set_label(cx, &self.label(ids!(summary.text)), &summary);
        self.view(ids!(summary.dot))
            .apply_over(cx, live! { draw_bg: { color: (color) } });
        let empty = state.hosts.is_empty();
        self.view(ids!(empty)).set_visible(cx, empty);
        self.view(ids!(section)).set_visible(cx, !empty);
        set_label(
            cx,
            &self.label(ids!(section.text)),
            tr!("电脑", "Computers"),
        );
        set_label(
            cx,
            &self.label(ids!(section.count)),
            &state.hosts.len().to_string(),
        );
        set_label(
            cx,
            &self.label(ids!(empty_title)),
            tr!("连接你的第一台电脑", "Connect your first computer"),
        );
        set_label(
            cx,
            &self.label(ids!(empty_body)),
            tr!(
                "Arco 在电脑上运行智能体，手机通过加密中继或你的私有网络查看会话、回复和审批。",
                "Arco runs the agents on your computer. The phone follows, answers and approves through an encrypted relay or your private network."
            ),
        );
        let steps = [
            tr!(
                "在电脑上打开 Arco，进入「设置 → 远程访问」。",
                "On the computer, open Arco and go to Settings → Remote access."
            ),
            tr!(
                "连接中继后选择「添加设备」，屏幕上会出现二维码。",
                "Connect the relay and choose Add device. A QR code appears."
            ),
            tr!(
                "点下方「添加电脑」扫码，在两台设备上核对代码后允许。",
                "Tap Add a computer below, scan, compare the codes on both screens and allow."
            ),
        ];
        for (number, (id, text)) in [ids!(step1), ids!(step2), ids!(step3)]
            .into_iter()
            .zip(steps)
            .enumerate()
        {
            let step = self.view(id);
            set_label(
                cx,
                &step.label(ids!(number.text)),
                &(number + 1).to_string(),
            );
            set_label(cx, &step.label(ids!(text)), text);
        }
        style::set_button(
            cx,
            &self.button(ids!(add)),
            tr!("添加电脑", "Add a computer"),
        );
        self.button(ids!(scan)).set_visible(cx, state.phone);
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
