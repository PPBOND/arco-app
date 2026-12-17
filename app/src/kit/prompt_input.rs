// Copyright the Moly Kit authors. Licensed under the Apache License, Version 2.0; see
// LICENSES/Apache-2.0.txt and NOTICE.
//
// Adapted from Moly Kit v0.2.4 `widgets/prompt_input.rs`. Changes for Arco: a plain multiline text
// input instead of the command popup input; attachments show as image thumbnails and file chips
// that can be removed one by one; a control row under the text holds a "+" for project files and
// phone images, the access mode, and the model with its reasoning effort, the way Kettu's phone
// composer does; the send button becomes Stop, Steer or Queue while a turn runs, with a separate
// Stop beside it once something is typed. No speech or realtime buttons. Colors, icons and the
// placeholder follow Kettu's phone composer and the interface language. The caret is reported,
// and the text can be replaced at it, for the `@` menu.

use arco_mobile_core::{session::DraftImage, tr};
use makepad_widgets::*;

use crate::images::{self, Cache as ImageCache};

live_design! {
    use link::theme::*;
    use link::widgets::*;
    use link::moly_kit_theme::*;
    use link::shaders::*;
    use crate::style::*;

    // The round send button. Steer and Queue widen it into a labelled capsule.
    SendFace = <Button> {
        width: 34, height: 34
        padding: 0, margin: 0
        align: {x: 0.5, y: 0.5}
        text: ""
        icon_walk: { width: 15, height: 15, margin: 0 }
        draw_icon: {
            color: #FFFFFF
            color_hover: #FFFFFF
            color_down: #FFFFFF
            color_focus: #FFFFFF
            color_disabled: #B0B0B0
        }
        draw_text: {
            color: #FFFFFF
            color_hover: #FFFFFF
            color_down: #FFFFFF
            color_focus: #FFFFFF
            color_disabled: #B0B0B0
            text_style: <THEME_FONT_BOLD> { font_size: 9.5 }
        }
        draw_bg: {
            instance enabled: 1.0
            uniform base: (ARCO_ACCENT)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.rect_size.y * 0.25);
                let pressed = vec4(self.base.xyz * 0.9, self.base.w);
                sdf.fill(mix(#EBEBED, mix(self.base, pressed, self.down), self.enabled));
                return sdf.result;
            }
        }
    }

    ComposerIcon = <Button> {
        width: 34, height: 34
        padding: 0, margin: 0
        text: ""
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 18, height: 18, margin: 0 }
        draw_icon: {
            color: (ARCO_MUTED)
            color_hover: (ARCO_TEXT)
            color_down: (ARCO_TEXT)
            color_focus: (ARCO_MUTED)
            color_disabled: (ARCO_FAINT)
        }
        draw_bg: {
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, min(self.rect_size.x, self.rect_size.y) * 0.5);
                sdf.fill(mix(#0000, #F0F0F1, self.down));
                return sdf.result;
            }
        }
    }

    // A capsule the user taps to open a sheet: the access mode or the model.
    ComposerPill = <View> {
        width: Fit, height: 32
        padding: {left: 8, right: 8}
        spacing: 4
        align: {y: 0.5}
        cursor: Hand
        show_bg: true
        draw_bg: {
            color: #00000000
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.rect_size.y * 0.25);
                sdf.fill(self.color);
                return sdf.result;
            }
        }
    }

    ModePill = <ComposerPill> {
        icon = <Icon> {
            icon_walk: { width: 13, height: 13 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/shield.svg"), color: (ARCO_TEXT2) }
        }
        label = <Label> {
            padding: 0
            draw_text: { color: (ARCO_TEXT2), text_style: <THEME_FONT_REGULAR> { font_size: 9.5 } }
        }
    }

    ModelPill = <ComposerPill> {
        label = <Label> {
            padding: 0
            draw_text: { color: (ARCO_TEXT), text_style: <THEME_FONT_BOLD> { font_size: 9.5 } }
        }
        suffix_box = <View> {
            width: Fit, height: Fit
            suffix = <Label> {
                padding: 0
                draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: 9.5 } }
            }
        }
        <Icon> {
            icon_walk: { width: 10, height: 10 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/down.svg"), color: (ARCO_FAINT) }
        }
    }

    RemoveBadge = <Button> {
        width: 20, height: 20
        padding: 0, margin: 2
        text: ""
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 8, height: 8, margin: 0 }
        draw_icon: {
            svg_file: dep("crate://self/resources/icons/close.svg")
            color: #FFFFFF
            color_hover: #FFFFFF
            color_down: #FFFFFF
            color_focus: #FFFFFF
        }
        draw_bg: {
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, min(self.rect_size.x, self.rect_size.y) * 0.5);
                sdf.fill(mix(#x1F1F1FB0, #x1F1F1F, self.down));
                return sdf.result;
            }
        }
    }

    AttachedImage = <View> {
        visible: false
        width: 56, height: 56
        flow: Overlay
        cursor: Hand
        image = <RoundImage> { width: 56, height: 56, draw_bg: { radius: 4.0 } }
        <View> {
            width: Fill, height: Fill
            align: {x: 1.0, y: 0.0}
            remove = <RemoveBadge> {}
        }
    }

    FileChip = <RoundedView> {
        visible: false
        width: Fit, height: 30
        padding: {left: 9, right: 0}
        spacing: 4
        align: {y: 0.5}
        draw_bg: { color: (ARCO_SUBTLE), border_radius: 7.0 }
        <Icon> {
            icon_walk: { width: 12, height: 12 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/file.svg"), color: (ARCO_MUTED) }
        }
        name = <Label> {
            padding: 0
            draw_text: { color: (ARCO_TEXT2), text_style: <THEME_FONT_REGULAR> { font_size: 9.0 } }
        }
        remove = <Button> {
            width: 28, height: 28
            padding: 0, margin: 0
            text: ""
            align: {x: 0.5, y: 0.5}
            icon_walk: { width: 8, height: 8, margin: 0 }
            draw_icon: {
                svg_file: dep("crate://self/resources/icons/close.svg")
                color: (ARCO_MUTED)
                color_hover: (ARCO_TEXT)
                color_down: (ARCO_TEXT)
                color_focus: (ARCO_MUTED)
            }
            draw_bg: { fn pixel(self) -> vec4 { return vec4(0.0); } }
        }
    }

    pub PromptInput = {{PromptInput}} <RoundedView> {
        send_icon: dep("crate://self/resources/icons/up.svg"),
        stop_icon: dep("crate://self/resources/icons/stop.svg"),
        steer_icon: dep("crate://self/resources/icons/bolt.svg"),
        queue_icon: dep("crate://self/resources/icons/queue.svg"),
        width: Fill, height: Fit
        flow: Down
        padding: {top: 4, bottom: 5, left: 6, right: 6}
        draw_bg: {
            color: #FFFFFF,
            border_radius: 12.5,
            border_color: #00000014,
            border_size: 1.0,
        }
        attachments = <View> {
            visible: false
            width: Fill, height: Fit
            flow: RightWrap, spacing: 6
            padding: {left: 4, right: 4, top: 4, bottom: 2}
            img0 = <AttachedImage> {}
            img1 = <AttachedImage> {}
            img2 = <AttachedImage> {}
            img3 = <AttachedImage> {}
            file0 = <FileChip> {}
            file1 = <FileChip> {}
            file2 = <FileChip> {}
            more_box = <View> {
                visible: false
                width: Fit, height: 30
                align: {y: 0.5}
                more = <Label> {
                    padding: 0
                    draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: 9.0 } }
                }
            }
        }
        text_input = <TextInput> {
            width: Fill
            height: Fit { min: 40, max: 160 }
            padding: {top: 9, bottom: 5, left: 8, right: 8}
            is_multiline: true
            autocapitalize: Sentences
            draw_bg: {
                fn pixel(self) -> vec4 {
                    return vec4(0.);
                }
            }
            draw_text: {
                color: (ARCO_TEXT)
                color_hover: (ARCO_TEXT)
                color_focus: (ARCO_TEXT)
                color_empty: (ARCO_FAINT)
                color_empty_focus: (ARCO_FAINT)
                text_style: { font_size: 12, line_spacing: 1.4 }
            }
            draw_selection: {
                color: #CCE0FA
                color_hover: #CCE0FA
                color_focus: #CCE0FA
            }
            draw_cursor: {
                color: (ARCO_PRIMARY)
            }
        }
        controls = <View> {
            width: Fill, height: 38
            flow: Right, spacing: 2
            align: {y: 0.5}
            plus = <ComposerIcon> {
                draw_icon: { svg_file: dep("crate://self/resources/icons/add.svg") }
            }
            <View> { width: Fill,height: 1 }
            stop = <SendFace> {
                visible: false
                margin: {left: 4}
                draw_bg: { base: (ARCO_INK) }
                draw_icon: { svg_file: dep("crate://self/resources/icons/stop.svg") }
                icon_walk: { width: 11, height: 11 }
            }
            submit = <SendFace> {
                margin: {left: 4}
                enable_long_press: true
            }
        }
        options_bar = <View> {
            width: Fill,height: Fit
            flow: Right, align: {y:0.5}
            mode = <ModePill> { visible: false }
            <View> { width: Fill, height: 1 }
            model = <ModelPill> { visible: false }

        }
    }

    // Kettu's composer tray: a grey band around the white card, with the computer, the project
    // and how full the context is under it. Defined after the composer it holds: the DSL only
    // looks back.
    pub ComposerTray = <View> {
        width: Fill, height: Fit
        padding: {left: 8, right: 8, top: 4, bottom: 8}
        tray = <RoundedView> {
            width: Fill, height: Fit
            flow: Down
            padding: {left: 5, right: 5, top: 5, bottom: 0}
            draw_bg: { color: (ARCO_TRAY), border_radius: 15.0, border_size: 1.0, border_color: #0000000A }
            prompt = <PromptInput> {}
            footer = <View> {
                width: Fill, height: 32
                padding: {left: 12, right: 12}
                spacing: 5
                align: {y: 0.5}
                <Icon> {
                    icon_walk: { width: 12, height: 12 }
                    draw_icon: { svg_file: dep("crate://self/resources/icons/computer.svg"), color: (ARCO_MUTED) }
                }
                host = <Label> {
                    padding: 0
                    draw_text: { color: (ARCO_TEXT2), text_style: <THEME_FONT_REGULAR> { font_size: 9.4 } }
                }
                project_box = <View> {
                    width: Fit, height: Fit
                    margin: {left: 8}
                    spacing: 5
                    align: {y: 0.5}
                    <Icon> {
                        icon_walk: { width: 12, height: 12 }
                        draw_icon: { svg_file: dep("crate://self/resources/icons/folder.svg"), color: (ARCO_MUTED) }
                    }
                    project = <Label> {
                        padding: 0
                        draw_text: { color: (ARCO_TEXT2), text_style: <THEME_FONT_REGULAR> { font_size: 9.4 } }
                    }
                }
                <View> { width: Fill, height: 1 }
                context = <Label> {
                    padding: 0
                    draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: 9.4 } }
                }
            }
        }
    }
}

/// What the send button does now.
#[derive(Debug, Default, Copy, Clone, PartialEq, Eq)]
pub enum Task {
    #[default]
    Send,
    /// A turn runs and nothing is typed.
    Stop,
    /// A turn runs: send the typed message into it now.
    Steer,
    /// A turn runs: send the typed message after it.
    Queue,
}

/// Attachment slots the composer shows before it counts the rest.
const IMAGE_SLOTS: usize = 4;
const FILE_SLOTS: usize = 3;
/// Thumbnails of attached phone images, in layout units.
const THUMB: f64 = 56.0;

/// The composer: attachments, text, the option capsules, and the send button.
#[derive(Live, Widget, LiveHook)]
pub struct PromptInput {
    #[deref]
    deref: View,

    #[live]
    pub send_icon: LiveValue,
    #[live]
    pub stop_icon: LiveValue,
    #[live]
    pub steer_icon: LiveValue,
    #[live]
    pub queue_icon: LiveValue,

    #[rust]
    task: Task,
    #[rust]
    enabled: bool,
    /// The face last applied to the send button.
    #[rust]
    face: Option<(Task, bool)>,
    /// The image ID and file path behind each attachment slot as last drawn.
    #[rust]
    image_ids: Vec<String>,
    #[rust]
    file_paths: Vec<String>,
    #[rust]
    thumbs: ImageCache,
    #[rust]
    thumbnails_changed: bool,
}

const IMAGE_IDS: [&[LiveId]; IMAGE_SLOTS] = [ids!(img0), ids!(img1), ids!(img2), ids!(img3)];
const FILE_IDS: [&[LiveId]; FILE_SLOTS] = [ids!(file0), ids!(file1), ids!(file2)];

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
        // A thumbnail decoded in the background: draw again so the screen shows it.
        if let Event::Signal = event
            && self.thumbs.poll(cx)
        {
            self.thumbnails_changed = true;
            self.redraw(cx);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        self.apply_face(cx);
        self.deref.draw_walk(cx, scope, walk)
    }
}

impl PromptInput {
    fn apply_face(&mut self, cx: &mut Cx) {
        let face = (self.task, self.enabled);
        if self.face == Some(face) {
            return;
        }
        self.face = Some(face);
        let button = self.button(ids!(submit));
        let (icon, label, base, ink) = match self.task {
            Task::Send => (self.send_icon.clone(), "", rgb(0xF2581B), rgb(0xFFFFFF)),
            Task::Stop => (self.stop_icon.clone(), "", rgb(0x1F1F1F), rgb(0xFFFFFF)),
            Task::Steer => (
                self.steer_icon.clone(),
                tr!("引导", "Steer"),
                rgb(0xE8F0FC),
                rgb(0x0A59CC),
            ),
            Task::Queue => (
                self.queue_icon.clone(),
                tr!("排队", "Queue"),
                rgb(0xF4F4F5),
                rgb(0x5C5C5C),
            ),
        };
        let enabled = if self.enabled { 1.0 } else { 0.0 };
        let ink = if self.enabled { ink } else { rgb(0xB0B0B0) };
        if label.is_empty() {
            let size = if self.task == Task::Stop { 11.0 } else { 15.0 };
            button.apply_over(
                cx,
                live! {
                    width: 34, padding: 0
                    icon_walk: { width: (size), height: (size), margin: 0 }
                },
            );
        } else {
            button.apply_over(
                cx,
                live! {
                    width: Fit, padding: {left: 10, right: 12}
                    icon_walk: { width: 13, height: 13, margin: {right: 4} }
                },
            );
        }
        button.apply_over(
            cx,
            live! {
                draw_icon: { svg_file: (icon), color: (ink), color_hover: (ink), color_down: (ink), color_focus: (ink) }
                draw_text: { color: (ink), color_hover: (ink), color_down: (ink), color_focus: (ink) }
                draw_bg: { base: (base), enabled: (enabled) }
            },
        );
        button.set_text(cx, label);
        button.set_enabled(cx, self.enabled);
    }

    /// The send button was tapped while enabled. What it means depends on [`Self::task`].
    pub fn submitted(&self, actions: &Actions) -> bool {
        self.enabled && self.button(ids!(submit)).clicked(actions)
    }

    /// The send button was held while it steers or queues: the user wants to choose.
    pub fn send_options_requested(&self, actions: &Actions) -> bool {
        self.enabled
            && matches!(self.task, Task::Steer | Task::Queue)
            && self.button(ids!(submit)).long_pressed(actions)
    }

    pub fn stop_pressed(&self, actions: &Actions) -> bool {
        self.button(ids!(stop)).clicked(actions)
    }

    pub fn plus_pressed(&self, actions: &Actions) -> bool {
        self.button(ids!(plus)).clicked(actions)
    }

    pub fn model_pressed(&self, actions: &Actions) -> bool {
        tapped(&self.view(ids!(model)), actions)
    }

    pub fn mode_pressed(&self, actions: &Actions) -> bool {
        tapped(&self.view(ids!(mode)), actions)
    }

    /// The ID of the phone image whose remove badge was tapped.
    pub fn removed_image(&self, actions: &Actions) -> Option<String> {
        IMAGE_IDS
            .iter()
            .zip(&self.image_ids)
            .find(|(slot, _)| self.view(slot).button(ids!(remove)).clicked(actions))
            .map(|(_, id)| id.clone())
    }

    /// The ID of the phone image the user tapped to see.
    pub fn opened_image(&self, actions: &Actions) -> Option<String> {
        IMAGE_IDS
            .iter()
            .zip(&self.image_ids)
            .find(|(slot, _)| tapped(&self.view(slot), actions))
            .map(|(_, id)| id.clone())
    }

    /// The host path of the file chip whose remove button was tapped.
    pub fn removed_file(&self, actions: &Actions) -> Option<String> {
        FILE_IDS
            .iter()
            .zip(&self.file_paths)
            .find(|(slot, _)| self.view(slot).button(ids!(remove)).clicked(actions))
            .map(|(_, path)| path.clone())
    }

    /// The text the user typed, when it changed.
    pub fn changed(&self, actions: &Actions) -> Option<String> {
        self.text_input(ids!(text_input)).changed(actions)
    }

    /// The caret's byte index in the text.
    pub fn caret(&self) -> usize {
        self.text_input(ids!(text_input)).cursor().index
    }

    /// Replaces the text, for example with an `@` entry chosen from the menu, and puts the caret
    /// at the byte index `caret`, keeping the keyboard on the field so typing goes on.
    pub fn set_text_at(&mut self, cx: &mut Cx, text: &str, caret: usize) {
        let input = self.text_input(ids!(text_input));
        input.set_text(cx, text);
        let cursor = makepad_widgets::makepad_draw::text::selection::Cursor {
            index: caret.min(text.len()),
            prefer_next_row: false,
        };
        input.set_cursor(cx, cursor, false);
        input.set_key_focus(cx);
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

    /// Shows the separate Stop beside a send that steers or queues.
    pub fn set_stop(&mut self, cx: &mut Cx, visible: bool, enabled: bool) {
        let stop = self.button(ids!(stop));
        stop.set_visible(cx, visible);
        stop.set_enabled(cx, enabled);
        let amount = if enabled { 1.0 } else { 0.0 };
        stop.apply_over(cx, live! { draw_bg: { enabled: (amount) } });
    }

    pub fn set_placeholder(&mut self, cx: &mut Cx, text: &str) {
        crate::style::set_placeholder(cx, &self.text_input(ids!(text_input)), text);
    }

    pub fn set_plus_visible(&mut self, cx: &mut Cx, visible: bool) {
        self.button(ids!(plus)).set_visible(cx, visible);
    }

    /// The access mode capsule: its value, drawn red when it relaxes safeguards.
    pub fn set_mode(&mut self, cx: &mut Cx, mode: Option<(&str, bool)>) {
        let pill = self.view(ids!(mode));
        pill.set_visible(cx, mode.is_some());
        let Some((label, danger)) = mode else {
            return;
        };
        let (ink, fill) = if danger {
            (rgb(0xDC3F3A), rgb(0xFAF3F2))
        } else {
            (rgb(0x5C5C5C), vec4(0.0, 0.0, 0.0, 0.0))
        };
        pill.apply_over(cx, live! { draw_bg: { color: (fill) } });
        pill.widget(ids!(icon))
            .apply_over(cx, live! { draw_icon: { color: (ink) } });
        let text = pill.label(ids!(label));
        text.apply_over(cx, live! { draw_text: { color: (ink) } });
        crate::style::set_label(cx, &text, &crate::text::one_line(label, 8));
    }

    /// The model capsule: the model's name and, muted after it, the reasoning effort.
    pub fn set_model(&mut self, cx: &mut Cx, model: Option<(&str, Option<&str>)>) {
        let pill = self.view(ids!(model));
        pill.set_visible(cx, model.is_some());
        let Some((name, effort)) = model else {
            return;
        };
        crate::style::set_label(
            cx,
            &pill.label(ids!(label)),
            &crate::text::one_line(name, 12),
        );
        pill.view(ids!(suffix_box))
            .set_visible(cx, effort.is_some());
        if let Some(effort) = effort {
            crate::style::set_label(
                cx,
                &pill.label(ids!(suffix)),
                &crate::text::one_line(effort, 6),
            );
        }
    }

    /// Shows the attached host files and phone images, or hides the row when there are none.
    pub fn set_attachments(&mut self, cx: &mut Cx, files: &[String], images: &[DraftImage]) {
        self.view(ids!(attachments))
            .set_visible(cx, !files.is_empty() || !images.is_empty());
        self.image_ids = images.iter().map(|image| image.id.clone()).collect();
        for (index, slot) in IMAGE_IDS.iter().enumerate() {
            let view = self.view(slot);
            let decoded = images.get(index).and_then(|image| {
                let key = images::content_key(&format!("draft/{}", image.id), &image.data);
                self.thumbs
                    .get(&key, images::THUMB_SIDE, || Some(image.data.to_string()))
            });
            view.set_visible(cx, images.get(index).is_some());
            let picture = view.image(ids!(image));
            match decoded {
                Some(decoded) => {
                    // Square thumbnails show the middle of the picture.
                    let (width, height) =
                        (decoded.width.max(1) as f32, decoded.height.max(1) as f32);
                    let (scale, pan) = if width > height {
                        let scale = height / width;
                        (vec2(scale, 1.0), vec2((1.0 - scale) * 0.5, 0.0))
                    } else {
                        let scale = width / height;
                        (vec2(1.0, scale), vec2(0.0, (1.0 - scale) * 0.5))
                    };
                    picture.set_texture(cx, Some(decoded.texture));
                    picture.apply_over(
                        cx,
                        live! { draw_bg: { image_scale: (scale), image_pan: (pan) } },
                    );
                }
                None => picture.set_texture(cx, None),
            }
            picture.apply_over(cx, live! { width: (THUMB), height: (THUMB) });
        }
        self.file_paths = files.iter().take(FILE_SLOTS).cloned().collect();
        for (index, slot) in FILE_IDS.iter().enumerate() {
            let chip = self.view(slot);
            chip.set_visible(cx, index < files.len());
            if let Some(path) = files.get(index) {
                let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
                crate::style::set_label(cx, &chip.label(ids!(name)), &shorten(name, 24));
            }
        }
        let hidden = files.len().saturating_sub(FILE_SLOTS);
        self.view(ids!(more_box)).set_visible(cx, hidden > 0);
        if hidden > 0 {
            crate::style::set_label(cx, &self.label(ids!(more)), &format!("+{hidden}"));
        }
    }
}

/// A view was tapped, not dragged.
fn tapped(view: &ViewRef, actions: &Actions) -> bool {
    view.finger_up(actions).is_some_and(|up| up.was_tap())
}

/// At most `max` characters, the end cut off with an ellipsis.
fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut short: String = text.chars().take(max.saturating_sub(1)).collect();
    short.push('…');
    short
}

fn rgb(hex: u32) -> Vec4 {
    let channel = |shift: u32| ((hex >> shift) & 0xFF) as f32 / 255.0;
    vec4(channel(16), channel(8), channel(0), 1.0)
}

impl PromptInputRef {
    pub fn take_thumbnails_changed(&self) -> bool {
        self.borrow_mut().is_some_and(|mut p| std::mem::take(&mut p.thumbnails_changed))
    }

    /// See [`PromptInput::configure`].
    pub fn configure(&self, cx: &mut Cx, task: Task, enabled: bool, locked: bool) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.configure(cx, task, enabled, locked);
        }
    }

    pub fn set_stop(&self, cx: &mut Cx, visible: bool, enabled: bool) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.set_stop(cx, visible, enabled);
        }
    }

    pub fn set_placeholder(&self, cx: &mut Cx, text: &str) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.set_placeholder(cx, text);
        }
    }

    pub fn set_plus_visible(&self, cx: &mut Cx, visible: bool) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.set_plus_visible(cx, visible);
        }
    }

    pub fn set_mode(&self, cx: &mut Cx, mode: Option<(&str, bool)>) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.set_mode(cx, mode);
        }
    }

    pub fn set_model(&self, cx: &mut Cx, model: Option<(&str, Option<&str>)>) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.set_model(cx, model);
        }
    }

    /// See [`PromptInput::set_attachments`].
    pub fn set_attachments(&self, cx: &mut Cx, files: &[String], images: &[DraftImage]) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.set_attachments(cx, files, images);
        }
    }

    pub fn submitted(&self, actions: &Actions) -> bool {
        self.borrow().is_some_and(|inner| inner.submitted(actions))
    }

    pub fn send_options_requested(&self, actions: &Actions) -> bool {
        self.borrow()
            .is_some_and(|inner| inner.send_options_requested(actions))
    }

    pub fn stop_pressed(&self, actions: &Actions) -> bool {
        self.borrow()
            .is_some_and(|inner| inner.stop_pressed(actions))
    }

    pub fn plus_pressed(&self, actions: &Actions) -> bool {
        self.borrow()
            .is_some_and(|inner| inner.plus_pressed(actions))
    }

    pub fn model_pressed(&self, actions: &Actions) -> bool {
        self.borrow()
            .is_some_and(|inner| inner.model_pressed(actions))
    }

    pub fn mode_pressed(&self, actions: &Actions) -> bool {
        self.borrow()
            .is_some_and(|inner| inner.mode_pressed(actions))
    }

    pub fn removed_image(&self, actions: &Actions) -> Option<String> {
        self.borrow().and_then(|inner| inner.removed_image(actions))
    }

    pub fn opened_image(&self, actions: &Actions) -> Option<String> {
        self.borrow().and_then(|inner| inner.opened_image(actions))
    }

    pub fn removed_file(&self, actions: &Actions) -> Option<String> {
        self.borrow().and_then(|inner| inner.removed_file(actions))
    }

    pub fn changed(&self, actions: &Actions) -> Option<String> {
        self.borrow().and_then(|inner| inner.changed(actions))
    }

    pub fn caret(&self) -> usize {
        self.borrow().map_or(0, |inner| inner.caret())
    }

    /// See [`PromptInput::set_text_at`].
    pub fn set_text_at(&self, cx: &mut Cx, text: &str, caret: usize) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.set_text_at(cx, text, caret);
        }
    }

    pub fn task(&self) -> Task {
        self.borrow().map(|inner| inner.task()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_labels_end_in_an_ellipsis() {
        assert_eq!(shorten("gpt-5.2-codex", 22), "gpt-5.2-codex");
        assert_eq!(shorten("一二三四五六", 4), "一二三…");
    }
}
