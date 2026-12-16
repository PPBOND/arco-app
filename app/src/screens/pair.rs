//! Pairing: paste or type the link the desktop shows, check where the code goes, then pair.

use arco_mobile_core::pairing;
use makepad_widgets::*;

use crate::{
    state::{AppAction, AppState},
    style,
};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    pub PairScreen = {{PairScreen}} {
        width: Fill, height: Fill
        flow: Down
        <ScrollYView> {
            width: Fill, height: Fill
            flow: Down, spacing: 14
            padding: 16
            <Card> {
                <StrongText> { text: "Pairing link or host address" }
                <MutedText> {
                    width: Fill
                    text: "Paste the link from Arco's remote access settings, for example https://host.tailnet.ts.net/#pair=…, or type the address."
                }
                link = <Field> { empty_text: "Long-press to paste the link", input_mode: Url, autocapitalize: None, autocorrect: Disabled }
                destination = <MutedText> { width: Fill }
                insecure = <View> {
                    visible: false
                    width: Fill, height: Fit
                    flow: Down, spacing: 6
                    <ErrorText> {
                        width: Fill
                        text: "This private network address uses plain HTTP. Anyone on the same network can read the session. Only continue on a network you trust."
                    }
                    allow_insecure = <CheckBox> {
                        text: "I trust this network"
                        draw_text: { color: #101828 }
                    }
                }
            }
            <Card> {
                <StrongText> { text: "Pairing code" }
                code = <Field> { empty_text: "8 characters", autocapitalize: None, autocorrect: Disabled }
                <StrongText> { text: "Name for this phone" }
                device_name = <Field> { empty_text: "Phone" }
            }
            error = <ErrorText> { width: Fill }
            busy = <MutedText> { width: Fill }
            submit = <ArcoButton> { width: Fill, text: "Pair" }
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
                form.link = text;
                // A scanned or pasted link fills in its code.
                if let Ok(link) = pairing::parse_link(&form.link)
                    && let Some(code) = link.code
                {
                    form.code = code;
                }
                form.error = None;
                state.revision += 1;
            }
            let form = &mut state.pair;
            if let Some(text) = self.text_input(ids!(code)).changed(actions) {
                form.code = text;
                form.error = None;
            }
            if let Some(text) = self.text_input(ids!(device_name)).changed(actions) {
                form.device_name = text;
            }
            if let Some(allowed) = self.check_box(ids!(allow_insecure)).changed(actions) {
                form.allow_insecure = allowed;
                state.revision += 1;
            }
            // The destination line and the Pair button depend on what was typed.
            self.redraw(cx);
        }
        if self.button(ids!(submit)).clicked(actions) {
            cx.widget_action(uid, &scope.path, AppAction::SubmitPairing);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        if let Some(state) = scope.data.get::<AppState>() {
            let form = &state.pair;
            self.set_field(cx, ids!(link), &form.link);
            self.set_field(cx, ids!(code), &form.code);
            self.set_field(cx, ids!(device_name), &form.device_name);
            let (destination, insecure) = match pairing::parse_link(&form.link) {
                Ok(link) => (
                    format!("The code is sent only to {}.", link.origin),
                    link.origin.is_insecure(),
                ),
                Err(error) if !form.link.trim().is_empty() => (error.to_string(), false),
                Err(_) => (String::new(), false),
            };
            self.label(ids!(destination)).set_text(cx, &destination);
            self.view(ids!(insecure)).set_visible(cx, insecure);
            self.check_box(ids!(allow_insecure))
                .set_active(cx, form.allow_insecure);
            self.label(ids!(error))
                .set_text(cx, form.error.as_deref().unwrap_or_default());
            self.label(ids!(busy))
                .set_text(cx, if form.busy { "Pairing…" } else { "" });
            let ready = !form.busy && (!insecure || form.allow_insecure);
            style::set_enabled(cx, &self.button(ids!(submit)), ready);
        }
        self.view.draw_walk(cx, scope, walk)
    }
}

impl PairScreen {
    fn set_field(&mut self, cx: &mut Cx, id: &[LiveId], value: &str) {
        let input = self.text_input(id);
        if input.text() != value {
            input.set_text(cx, value);
        }
    }
}
