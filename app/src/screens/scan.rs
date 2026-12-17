//! Scanning the computer's QR code: the camera preview and what to do when it cannot work.

use arco_mobile_core::tr;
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

    pub ScanScreen = {{ScanScreen}} {
        width: Fill, height: Fill
        flow: Down, spacing: 18
        padding: {left: 20, right: 20, top: 8, bottom: 20}
        align: {x: 0.5}
        <RoundedView> {
            width: Fill, height: 360
            draw_bg: { color: #x1F1F1F, border_radius: 12.0 }
            align: {x: 0.5, y: 0.5}
            preview = <Image> { width: 320, height: 320, fit: Smallest }
        }
        status = <ArcoText> { width: Fill, align: {x: 0.5} }
        manual = <QuietButton> {
            width: Fill, height: 46
            draw_icon: { svg_file: dep("crate://self/resources/icons/paste.svg") }
        }
        note = <SmallText> { width: Fill, align: {x: 0.5}, draw_text: { color: (ARCO_MUTED) } }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct ScanScreen {
    #[deref]
    view: View,
}

impl Widget for ScanScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        if let Event::Actions(actions) = event
            && self.button(ids!(manual)).clicked(actions)
        {
            cx.widget_action(self.widget_uid(), &scope.path, AppAction::Back);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        if let Some(state) = scope.data.get::<AppState>() {
            set_label(cx, &self.label(ids!(status)), &state.scan_status);
        }
        style::set_button(
            cx,
            &self.button(ids!(manual)),
            tr!("改为粘贴邀请", "Paste the invitation instead"),
        );
        set_label(
            cx,
            &self.label(ids!(note)),
            tr!(
                "只识别 Arco 的邀请和配对链接，不会打开其中的网址。",
                "Only Arco invitations and pairing links are read; no link is opened."
            ),
        );
        self.view.draw_walk(cx, scope, walk)
    }
}
