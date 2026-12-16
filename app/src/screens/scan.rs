//! Scanning the pairing QR code: the camera preview and what to do when it cannot work.

use makepad_widgets::*;

use crate::state::{AppAction, AppState};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    pub ScanScreen = {{ScanScreen}} {
        width: Fill, height: Fill
        flow: Down, spacing: 16
        padding: 16
        align: {x: 0.5}
        <RoundedView> {
            width: 300, height: 300
            draw_bg: { color: #101828, border_radius: 12.0 }
            align: {x: 0.5, y: 0.5}
            preview = <Image> { width: 300, height: 300, fit: Smallest }
        }
        status = <ArcoText> { width: Fill }
        manual = <QuietButton> { text: "Paste or type the link instead" }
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
            self.label(ids!(status)).set_text(cx, &state.scan_status);
        }
        self.view.draw_walk(cx, scope, walk)
    }
}
