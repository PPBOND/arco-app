// Copyright the Moly Kit authors. Licensed under the Apache License, Version 2.0; see
// apps/arco-mobile/LICENSES/Apache-2.0.txt and apps/arco-mobile/NOTICE.
//
// Adapted from Moly Kit v0.2.4 `widgets/prompt_input.rs`. Changes for Arco: a plain multiline text
// input instead of the command popup input; the attach button picks a file inside the host
// project, and an image button adds a phone image for agents that accept images; no model
// selector, speech or realtime buttons. The send and stop task switch is kept. Colors, icons and
// the placeholder follow Kettu's phone composer and the interface language.

use arco_mobile_core::{tr, trf};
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
                    return #D6D4CD;
                }
                return #F2661B;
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
            color: #85837C
            color_hover: #1C1C1A
            color_down: #3366E6
        }
        draw_bg: {
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, min(self.rect_size.x, self.rect_size.y) * 0.5);
                sdf.fill(mix(#0000, #F0EFEA, self.down));
                return sdf.result;
            }
        }
    }

    pub PromptInput = {{PromptInput}} <RoundedView> {
        send_icon: dep("crate://self/resources/icons/up.svg"),
        stop_icon: dep("crate://self/resources/icons/stop.svg"),
        width: Fill, height: Fit
        flow: Down
        spacing: 4
        padding: {top: 8, bottom: 8, left: 10, right: 8}
        draw_bg: {
            color: #fff,
            border_radius: 10.0,
            border_color: #E3E1DA,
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
                draw_text: { wrap: Ellipsis, text_style: <THEME_FONT_REGULAR> { font_size: 9.0 }, color: #x45433E }
            }
            clear_files = <ButtonFlat> {
                padding: {left: 6, right: 6, top: 2, bottom: 2}
                draw_text: { color: #D14343, text_style: <THEME_FONT_REGULAR> { font_size: 9.0 } }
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
                is_multiline: true
                autocapitalize: Sentences
                draw_bg: {
                    fn pixel(self) -> vec4 {
                        return vec4(0.);
                    }
                }
                draw_text: {
                    color: #1C1C1A
                    color_hover: #1C1C1A
                    color_focus: #1C1C1A
                    color_empty: #AFADA6
                    color_empty_focus: #AFADA6
                    text_style: {font_size: 11}
                }
                draw_selection: {
                    color: #C9D6FB
                    color_hover: #C9D6FB
                    color_focus: #C9D6FB
                }
                draw_cursor: {
                    color: #3366E6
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
        crate::style::set_placeholder(
            cx,
            &self.text_input(ids!(text_input)),
            tr!("给智能体发消息", "Message the agent"),
        );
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
            parts.push(trf!("{images} 张图片", "{images} image(s)"));
        }
        parts.extend(files.iter().cloned());
        self.view(ids!(files_row))
            .set_visible(cx, !parts.is_empty());
        self.label(ids!(files))
            .set_text(cx, &trf!("附件：{}", "Attached: {}", parts.join("，")));
        let clear = self.button(ids!(clear_files));
        let remove = tr!("移除", "Remove");
        if clear.text() != remove {
            clear.set_text(cx, remove);
        }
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
