// Copyright the Moly Kit authors. Licensed under the Apache License, Version 2.0; see
// apps/arco-mobile/LICENSES/Apache-2.0.txt and apps/arco-mobile/NOTICE.
//
// Adapted from Moly Kit v0.2.4 `widgets/prompt_input.rs`. Changes for Arco: a plain multiline text
// input instead of the command popup input; the attach button picks a file inside the host
// project, and an image button adds a phone image for agents that accept images; no model
// selector, speech or realtime buttons. The send and stop task switch is kept.

use makepad_widgets::*;

live_design! {
    use link::theme::*;
    use link::widgets::*;
    use link::moly_kit_theme::*;
    use link::shaders::*;

    SubmitButton = <Button> {
        width: 34,
        height: 34,
        text: "",
        padding: {right: 2},
        margin: {bottom: 2},

        draw_icon: {
            color: #fff
        }

        draw_bg: {
            instance enabled: 1.0
            fn get_color(self) -> vec4 {
                if self.enabled == 0.0 {
                    return #D0D5DD;
                }
                return #3451D1;
            }

            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                let center = self.rect_size * 0.5;
                let radius = min(self.rect_size.x, self.rect_size.y) * 0.5;

                sdf.circle(center.x, center.y, radius);
                sdf.fill_keep(self.get_color());

                return sdf.result
            }
        }
        icon_walk: {
            width: 14,
            height: 14
            margin: {top: 0, left: 2},
        }
    }

    AttachButton = <Button> {
        width: 34, height: 34
        padding: 0
        margin: {bottom: 2}
        text: ""
        icon_walk: { width: 20, height: 20, margin: 0 }
        draw_icon: {
            svg_file: dep("crate://self/resources/icons/attach.svg")
            color: #344054
            color_hover: #101828
            color_down: #3451D1
        }
        draw_bg: {
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, min(self.rect_size.x, self.rect_size.y) * 0.5);
                sdf.fill(mix(#0000, #E4E7EC, self.down));
                return sdf.result;
            }
        }
    }

    pub PromptInput = {{PromptInput}} <RoundedView> {
        send_icon: dep("crate://self/resources/kit/send.svg"),
        stop_icon: dep("crate://self/resources/kit/stop.svg"),
        width: Fill, height: Fit
        flow: Down
        spacing: 4
        padding: {top: 6, bottom: 6, left: 8, right: 8}
        draw_bg: {
            color: #fff,
            border_radius: 10.0,
            border_color: #D0D5DD,
            border_size: 1.0,
        }
        files_row = <View> {
            visible: false
            width: Fill, height: Fit
            align: {y: 0.5}
            spacing: 6
            padding: {left: 4}
            files = <Label> {
                width: Fill
                padding: 0
                draw_text: { wrap: Ellipsis, text_style: <THEME_FONT_REGULAR> { font_size: 9.0 }, color: #344054 }
            }
            clear_files = <ButtonFlat> {
                padding: {left: 6, right: 6, top: 2, bottom: 2}
                text: "Remove"
                draw_text: { color: #B42318, text_style: <THEME_FONT_REGULAR> { font_size: 9.0 } }
            }
        }
        center = <View> {
            width: Fill, height: Fit
            flow: Right
            align: {y: 1.0}
            spacing: 6
            attach = <AttachButton> {}
            image = <AttachButton> {
                visible: false
                draw_icon: { svg_file: dep("crate://self/resources/icons/image.svg") }
            }
            text_input = <TextInput> {
                width: Fill
                height: Fit { min: 36, max: 160 }
                padding: {top: 8, bottom: 8, left: 4, right: 4}
                empty_text: "Message"
                is_multiline: true
                autocapitalize: Sentences
                draw_bg: {
                    fn pixel(self) -> vec4 {
                        return vec4(0.);
                    }
                }
                draw_text: {
                    color: #101828
                    color_hover: #101828
                    color_focus: #101828
                    color_empty: #98A2B3
                    color_empty_focus: #98A2B3
                    text_style: {font_size: 11}
                }
                draw_selection: {
                    color: #d9e7e9
                    color_hover: #d9e7e9
                    color_focus: #d9e7e9
                }
                draw_cursor: {
                    color: #000
                }
            }
            submit = <SubmitButton> {}
        }
    }
}

#[derive(Debug, Default, Copy, Clone, PartialEq)]
pub enum Task {
    #[default]
    Send,
    Stop,
}

/// The composer: text, attached host files, and one button that sends or stops.
#[derive(Live, Widget, LiveHook)]
pub struct PromptInput {
    #[deref]
    deref: View,

    /// Icon used when the task is [`Task::Send`].
    #[live]
    pub send_icon: LiveValue,

    /// Icon used when the task is [`Task::Stop`].
    #[live]
    pub stop_icon: LiveValue,

    #[rust]
    task: Task,

    #[rust]
    enabled: bool,
}

impl Widget for PromptInput {
    fn set_text(&mut self, cx: &mut Cx, v: &str) {
        let input = self.text_input(ids!(text_input));
        if input.text() != v {
            input.set_text(cx, v);
        }
    }

    fn text(&self) -> String {
        self.text_input(ids!(text_input)).text()
    }

    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.deref.handle_event(cx, event, scope);
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let button = self.button(ids!(submit));
        let icon = match self.task {
            Task::Send => self.send_icon.clone(),
            Task::Stop => self.stop_icon.clone(),
        };
        button.apply_over(cx, live! { draw_icon: { svg_file: (icon) } });
        let amount = if self.enabled { 1.0 } else { 0.0 };
        button.apply_over(cx, live! { draw_bg: { enabled: (amount) } });
        button.set_enabled(cx, self.enabled);
        self.deref.draw_walk(cx, scope, walk)
    }
}

impl PromptInput {
    /// The submit button was pressed while enabled. What it means depends on [`Self::task`].
    pub fn submitted(&self, actions: &Actions) -> bool {
        self.enabled && self.button(ids!(submit)).clicked(actions)
    }

    pub fn attach_pressed(&self, actions: &Actions) -> bool {
        self.button(ids!(attach)).clicked(actions)
    }

    pub fn image_pressed(&self, actions: &Actions) -> bool {
        self.button(ids!(image)).clicked(actions)
    }

    pub fn clear_files_pressed(&self, actions: &Actions) -> bool {
        self.button(ids!(clear_files)).clicked(actions)
    }

    /// The text the user typed, when it changed.
    pub fn changed(&self, actions: &Actions) -> Option<String> {
        self.text_input(ids!(text_input)).changed(actions)
    }

    pub fn task(&self) -> Task {
        self.task
    }

    /// Sets the button's task and whether it accepts presses, and locks the text while a send
    /// is unresolved.
    pub fn configure(&mut self, cx: &mut Cx, task: Task, enabled: bool, locked: bool) {
        if self.task != task || self.enabled != enabled {
            self.task = task;
            self.enabled = enabled;
            self.redraw(cx);
        }
        let input = self.text_input(ids!(text_input));
        if input.is_read_only() != locked {
            input.set_is_read_only(cx, locked);
        }
    }

    /// Shows the attached host files and phone images, or hides the row when there are none.
    pub fn set_files(&mut self, cx: &mut Cx, files: &[String], images: usize) {
        let mut parts: Vec<String> = Vec::new();
        if images > 0 {
            parts.push(if images == 1 {
                "1 image".to_owned()
            } else {
                format!("{images} images")
            });
        }
        parts.extend(files.iter().cloned());
        self.view(ids!(files_row))
            .set_visible(cx, !parts.is_empty());
        self.label(ids!(files))
            .set_text(cx, &format!("Attached: {}", parts.join(", ")));
    }

    pub fn set_attach_visible(&mut self, cx: &mut Cx, visible: bool) {
        self.button(ids!(attach)).set_visible(cx, visible);
    }

    pub fn set_image_visible(&mut self, cx: &mut Cx, visible: bool) {
        self.button(ids!(image)).set_visible(cx, visible);
    }
}

impl PromptInputRef {
    /// See [`PromptInput::configure`].
    pub fn configure(&self, cx: &mut Cx, task: Task, enabled: bool, locked: bool) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.configure(cx, task, enabled, locked);
        }
    }

    /// See [`PromptInput::set_files`].
    pub fn set_files(&self, cx: &mut Cx, files: &[String], images: usize) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.set_files(cx, files, images);
        }
    }

    pub fn set_attach_visible(&self, cx: &mut Cx, visible: bool) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.set_attach_visible(cx, visible);
        }
    }

    pub fn set_image_visible(&self, cx: &mut Cx, visible: bool) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.set_image_visible(cx, visible);
        }
    }

    pub fn image_pressed(&self, actions: &Actions) -> bool {
        self.borrow()
            .is_some_and(|inner| inner.image_pressed(actions))
    }

    pub fn submitted(&self, actions: &Actions) -> bool {
        self.borrow().is_some_and(|inner| inner.submitted(actions))
    }

    pub fn attach_pressed(&self, actions: &Actions) -> bool {
        self.borrow()
            .is_some_and(|inner| inner.attach_pressed(actions))
    }

    pub fn clear_files_pressed(&self, actions: &Actions) -> bool {
        self.borrow()
            .is_some_and(|inner| inner.clear_files_pressed(actions))
    }

    pub fn changed(&self, actions: &Actions) -> Option<String> {
        self.borrow().and_then(|inner| inner.changed(actions))
    }

    pub fn task(&self) -> Task {
        self.borrow().map(|inner| inner.task()).unwrap_or_default()
    }
}
