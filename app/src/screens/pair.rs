//! Adding a computer: scan or paste its relay invitation (or a direct pairing link), check
//! where it leads, then pair. Through the relay both screens show the same code groups and the
//! user approves on the computer.

use arco_mobile_core::{pairing, relay, tr, trf};
use makepad_widgets::*;

use crate::{
    kit::controls::SwitchWidgetExt,
    state::{AppAction, AppState},
    style::{self, set_label},
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::kit::touch_scroll::*;
    use crate::kit::controls::*;

    // A field under its name, on a card.
    PairCard = <Card> {
        padding: {left: 16, right: 16, top: 14, bottom: 16}
        draw_bg: { corner: (ARCO_CORNER_CARD) }
    }

    FieldName = <ArcoText> {
        draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SECTION) } }
    }

    pub PairScreen = {{PairScreen}} {
        show_bg: true
        draw_bg: { color: (ARCO_DESK) }
        width: Fill, height: Fill
        flow: Down
        <TouchPage> {
            width: Fill, height: Fill
            content = {
                spacing: 14
                padding: {left: 16, right: 16, top: 12, bottom: 24}
                intro = <View> {
                    width: Fill, height: Fit
                    flow: Down, spacing: 8
                    align: {x: 0.5}
                    padding: {left: 12, right: 12, bottom: 8}
                    <SymbolTile> {
                        width: 72, height: 72
                        margin: {bottom: 6}
                        draw_bg: { corner: 19.0 }
                        icon = {
                            icon_walk: { width: 45, height: 45 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/computer.svg") }
                        }
                    }
                    title = <ArcoText> {
                        width: Fill
                        align: {x: 0.5}
                        draw_text: { text_style: <ArcoStrong> { font_size: 18.0 } }
                    }
                    body = <ArcoText> {
                        width: Fill
                        align: {x: 0.5}
                        draw_text: { color: (ARCO_MUTED), text_style: { font_size: (ARCO_SIZE_SUB), line_spacing: 1.4 } }
                    }
                }
                scan = <ArcoButton> {
                    visible: false
                    width: Fill
                    draw_icon: { svg_file: dep("crate://self/resources/icons/scan.svg") }
                }
                <PairCard> {
                    link_title = <FieldName> {}
                    link_box = <View> {
                        width: Fill, height: Fit
                        link = <Field> { input_mode: Url, autocapitalize: None, autocorrect: Disabled }
                    }
                    // A recognized invitation is a secret: it is summarized instead of shown.
                    invite = <View> {
                        visible: false
                        width: Fill, height: Fit
                        spacing: 10
                        align: {y: 0.5}
                        <Symbol> {
                            icon_walk: { width: 26, height: 26 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/done.svg"), color: (ARCO_GREEN) }
                        }
                        <View> {
                            width: Fill, height: Fit
                            flow: Down, spacing: 2
                            invite_title = <StrongText> { width: Fill }
                            invite_address = <MutedText> { width: Fill, flow: Right }
                        }
                        clear = <MiniButton> {}
                    }
                    destination = <View> {
                        visible: false
                        width: Fill, height: Fit
                        spacing: 6
                        <Symbol> {
                            icon_walk: { width: 17, height: 17 }
                            draw_icon: { svg_file: dep("crate://self/resources/icons/lock.svg"), color: (ARCO_GREEN) }
                        }
                        text = <MutedText> { width: Fill }
                    }
                    problem_box = <View> {
                        visible: false
                        width: Fill, height: Fit
                        problem = <ErrorText> { width: Fill, draw_text: { text_style: { font_size: (ARCO_SIZE_FACTS) } } }
                    }
                    insecure = <View> {
                        visible: false
                        width: Fill, height: Fit
                        flow: Down, spacing: 8
                        warning = <ErrorText> { width: Fill, draw_text: { text_style: { font_size: (ARCO_SIZE_FACTS) } } }
                        // The whole row turns it on and off.
                        allow_insecure = <View> {
                            width: Fill, height: 44
                            align: {y: 0.5}
                            spacing: 10
                            cursor: Hand
                            label = <ArcoText> { width: Fill }
                            switch = <Switch> {}
                        }
                    }
                }
                direct = <PairCard> {
                    visible: false
                    code_title = <FieldName> {}
                    code = <Field> { autocapitalize: None, autocorrect: Disabled }
                    name_title = <FieldName> { margin: {top: 4} }
                    device_name = <Field> {}
                }
                waiting = <PairCard> {
                    visible: false
                    spacing: 12
                    <View> {
                        width: Fill, height: Fit
                        spacing: 8
                        align: {y: 0.5}
                        <Dot> { draw_bg: { color: (ARCO_ACCENT) } }
                        wait_title = <StrongText> { width: Fill }
                    }
                    code_groups = <SmoothView> {
                        width: Fill, height: Fit
                        padding: {top: 16, bottom: 16, left: 12, right: 12}
                        align: {x: 0.5}
                        draw_bg: { color: (ARCO_ACCENT_SOFT), corner: (ARCO_CORNER_FIELD) }
                        text = <Label> {
                            padding: 0
                            draw_text: { color: (ARCO_TEXT), text_style: <ARCO_FONT_CODE> { font_size: 14.5 } }
                        }
                    }
                    wait_body = <MutedText> { width: Fill }
                }
                error_box = <View> {
                    visible: false
                    width: Fill, height: Fit
                    padding: {left: 16, right: 16}
                    error = <ErrorText> { width: Fill, draw_text: { text_style: { font_size: (ARCO_SIZE_SUB) } } }
                }
                submit = <ArcoButton> { width: Fill }
                <View> {
                    width: Fill, height: Fit
                    padding: {left: 16, right: 16}
                    note = <MutedText> { width: Fill, align: {x: 0.5} }
                }
            }
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct PairScreen {
    #[deref]
    view: View,
}

impl Widget for PairScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let uid = self.widget_uid();
        if let Some(state) = scope.data.get_mut::<AppState>() {
            let form = &mut state.pair;
            if let Some(text) = self.text_input(ids!(link)).changed(actions) {
                // A pasted link fills in its code; another address drops a code it filled.
                form.set_link(text);
                state.revision += 1;
            }
            let form = &mut state.pair;
            if let Some(text) = self.text_input(ids!(code)).changed(actions) {
                form.set_code(text);
            }
            if let Some(text) = self.text_input(ids!(device_name)).changed(actions) {
                form.device_name = text;
            }
            let tapped = self
                .view(ids!(allow_insecure))
                .finger_up(actions)
                .is_some_and(|up| up.was_tap());
            if tapped {
                // The confirmation covers the address in the field now, and only that one.
                let trusted =
                    pairing::parse_link(&form.link).is_ok_and(|link| form.trusts(&link.origin));
                form.set_trusted(!trusted);
                state.revision += 1;
            }
            // The destination line and the Pair button depend on what was typed.
            self.redraw(cx);
        }
        if self.button(ids!(submit)).clicked(actions) {
            cx.widget_action(uid, &scope.path, AppAction::SubmitPairing);
        }
        if self.button(ids!(scan)).clicked(actions) {
            cx.widget_action(uid, &scope.path, AppAction::ScanPairing);
        }
        if self.button(ids!(invite.clear)).clicked(actions)
            && let Some(state) = scope.data.get_mut::<AppState>()
        {
            state.pair.set_link(String::new());
            state.revision += 1;
            self.redraw(cx);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        if let Some(state) = scope.data.get::<AppState>() {
            self.fill(cx, state);
        }
        self.view.draw_walk(cx, scope, walk)
    }
}

impl PairScreen {
    fn fill(&mut self, cx: &mut Cx2d, state: &AppState) {
        let form = &state.pair;
        set_label(
            cx,
            &self.label(ids!(intro.title)),
            tr!("连接一台电脑", "Connect a computer"),
        );
        set_label(
            cx,
            &self.label(ids!(intro.body)),
            tr!(
                "在电脑上打开 Arco，进入「设置 → 远程访问」，选择「添加设备」。然后扫描二维码，或粘贴邀请。",
                "On the computer, open Arco, go to Settings → Remote access and choose Add device. Then scan the QR code or paste the invitation."
            ),
        );
        let scan = self.button(ids!(scan));
        scan.set_visible(cx, state.phone && !form.busy);
        style::set_button(cx, &scan, tr!("扫描二维码", "Scan the QR code"));
        set_label(
            cx,
            &self.label(ids!(link_title)),
            tr!("邀请或配对链接", "Invitation or pairing link"),
        );
        let link = self.text_input(ids!(link));
        style::set_placeholder(
            cx,
            &link,
            tr!(
                "长按粘贴 ARCO1. 邀请或链接",
                "Paste the ARCO1. invitation or link"
            ),
        );
        if link.text() != form.link {
            link.set_text(cx, &form.link);
        }
        self.set_field(cx, ids!(code), &form.code);
        self.set_field(cx, ids!(device_name), &form.device_name);
        set_label(
            cx,
            &self.label(ids!(code_title)),
            tr!("配对码", "Pairing code"),
        );
        style::set_placeholder(
            cx,
            &self.text_input(ids!(code)),
            tr!("8 位字符", "8 characters"),
        );
        set_label(
            cx,
            &self.label(ids!(name_title)),
            tr!("这台手机的名称", "Name for this phone"),
        );
        style::set_placeholder(
            cx,
            &self.text_input(ids!(device_name)),
            tr!("手机名称", "Phone name"),
        );

        let relay = form.is_relay();
        let mut address = None;
        let mut destination = None;
        let mut problem = String::new();
        let mut insecure = false;
        let mut trusted = false;
        let typed = !form.link.trim().is_empty();
        if relay {
            match relay::parse_invitation(&form.link) {
                Ok(invitation) => {
                    address = Some(relay::relay_address(&invitation.origin).to_owned());
                    destination = Some(trf!(
                        "将经中继 {} 连接电脑。中继只转发加密数据，看不到会话内容。",
                        "Connects through the relay {}. The relay only forwards encrypted data.",
                        relay::relay_address(&invitation.origin)
                    ));
                }
                Err(error) => problem = error.to_string(),
            }
        } else if typed {
            match pairing::parse_link(&form.link) {
                Ok(link) => {
                    destination = Some(trf!(
                        "配对码只会发给 {}。",
                        "The code is sent only to {}.",
                        link.origin
                    ));
                    insecure = link.origin.is_insecure();
                    trusted = form.trusts(&link.origin);
                }
                Err(error) => problem = error.to_string(),
            }
        }
        self.view(ids!(destination))
            .set_visible(cx, destination.is_some());
        set_label(
            cx,
            &self.label(ids!(destination.text)),
            destination.as_deref().unwrap_or_default(),
        );
        set_label(cx, &self.label(ids!(problem)), &problem);
        self.view(ids!(problem_box))
            .set_visible(cx, !problem.is_empty());
        self.view(ids!(link_box)).set_visible(cx, address.is_none());
        self.view(ids!(invite)).set_visible(cx, address.is_some());
        set_label(
            cx,
            &self.label(ids!(invite_title)),
            tr!("已识别中继邀请", "Relay invitation recognized"),
        );
        set_label(
            cx,
            &self.label(ids!(invite_address)),
            address.as_deref().unwrap_or_default(),
        );
        style::set_button(cx, &self.button(ids!(invite.clear)), tr!("清除", "Clear"));
        self.view(ids!(insecure)).set_visible(cx, insecure);
        set_label(
            cx,
            &self.label(ids!(insecure.warning)),
            tr!(
                "这个局域网地址使用不加密的 HTTP，同一网络里的人都能看到会话内容。只在你信任的网络中继续。",
                "This private network address uses plain HTTP. Anyone on the same network can read the session. Only continue on a network you trust."
            ),
        );
        set_label(
            cx,
            &self.label(ids!(allow_insecure.label)),
            tr!("我信任这个网络", "I trust this network"),
        );
        self.switch(ids!(allow_insecure.switch)).set(cx, trusted);
        self.view(ids!(direct)).set_visible(cx, typed && !relay);

        let waiting = form.relaying || form.code_groups.is_some();
        self.view(ids!(waiting)).set_visible(cx, waiting);
        let (title, groups, body) = match &form.code_groups {
            Some(groups) => (
                tr!("在电脑上核对并允许", "Compare and allow on the computer"),
                groups.as_str(),
                tr!(
                    "电脑的「远程访问」里会显示同样的 5 组代码。全部一致再点允许；不一致请拒绝。一分钟内有效。",
                    "Remote access on the computer shows the same five groups. Allow only if every group matches; otherwise deny. Valid for one minute."
                ),
            ),
            None => (
                tr!(
                    "正在经中继连接电脑…",
                    "Reaching the computer through the relay…"
                ),
                "···· ···· ···· ···· ····",
                tr!(
                    "连接建立后，这里会显示要核对的代码。",
                    "The codes to compare appear here once connected."
                ),
            ),
        };
        set_label(cx, &self.label(ids!(wait_title)), title);
        set_label(cx, &self.label(ids!(code_groups.text)), groups);
        set_label(cx, &self.label(ids!(wait_body)), body);

        let error = form.error.as_deref().unwrap_or_default();
        set_label(cx, &self.label(ids!(error)), error);
        self.view(ids!(error_box))
            .set_visible(cx, !error.is_empty());
        let submit = self.button(ids!(submit));
        submit.set_visible(cx, !waiting);
        style::set_button(cx, &submit, tr!("开始配对", "Pair"));
        let ready = !form.busy && typed && problem.is_empty() && (!insecure || trusted);
        style::set_enabled(cx, &submit, ready);
        set_label(
            cx,
            &self.label(ids!(note)),
            if relay || !typed {
                tr!(
                    "邀请 10 分钟内有效，只能使用一次。请像密码一样保管，不要截图或转发。",
                    "An invitation works once within ten minutes. Treat it like a password: no screenshots or forwarding."
                )
            } else {
                tr!(
                    "配对码只能使用一次，10 分钟内有效。",
                    "A pairing code works once within ten minutes."
                )
            },
        );
    }

    fn set_field(&mut self, cx: &mut Cx, id: &[LiveId], value: &str) {
        let input = self.text_input(id);
        if input.text() != value {
            input.set_text(cx, value);
        }
    }
}
