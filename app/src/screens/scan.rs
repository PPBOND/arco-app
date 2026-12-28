//! Scanning the computer's QR code: the camera preview and what to do when it cannot work.

use arco_mobile_core::tr;
use makepad_widgets::*;

use crate::{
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

    pub ScanScreen = {{ScanScreen}} {
        width: Fill, height: Fill
        show_bg: true
        draw_bg: {color: (ARCO_DESK)}
        <TouchPage> {
            width: Fill, height: Fill
            content = {
                spacing: 14
                padding: {left: 18, right: 18, top: 10, bottom: 20}
                align: {x: 0.5}
                frame = <RoundedView> {
                    width: Fill, height: 288
                    draw_bg: {color: #x151D29, border_radius: 12.0}
                    align: {x: 0.5, y: 0.5}
                    preview = <Image> {width: Fill, height: Fill, fit: Smallest}
                }
                status = <ArcoText> {width: Fill, align: {x: 0.5}, draw_text: {text_style: {font_size: (ARCO_SIZE_PILL)}}}
                manual = <QuietButton> {
                    width: Fill, height: 50
                    draw_icon: {svg_file: dep("crate://self/resources/icons/paste.svg")}
                }
                note = <MutedText> {width: Fill, align: {x: 0.5}}
            }
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct ScanScreen {
    #[deref]
    view: View,
    #[rust]
    frame_height: i64,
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
        let size = cx.turtle().inner_rect().size;
        let height = (size.x - 36.0).min(size.y - 168.0).clamp(108.0, 326.0).round() as i64;
        if self.frame_height != height {
            self.frame_height = height;
            let height = height as f64;
            self.view(ids!(frame)).apply_over(cx, live! {height: (height)});
        }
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
