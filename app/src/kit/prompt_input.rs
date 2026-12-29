// Copyright the Moly Kit authors. Licensed under the Apache License, Version 2.0; see
// LICENSES/Apache-2.0.txt and NOTICE.
//
// Adapted from Moly Kit v0.2.4 `widgets/prompt_input.rs`. Changes for Arco: a plain multiline text
// input instead of the command popup input; attachments show as image cards and file chips that
// can be removed one by one; one control row under the text holds a "+" for project files and
// phone images, the access mode, the model with its reasoning effort, and the round send button,
// the way Kettu's phone composer does; the send button becomes Stop, Steer or Queue while a turn
// runs, with a separate Stop beside it once something is typed. No speech or realtime buttons.
// Colors, icons and the placeholder follow Kettu's phone composer and the interface language.
// The caret is reported, and the text can be replaced at it, for the `@` menu. A tap anywhere on
// the card that hits no control opens the keyboard.

use arco_mobile_core::{session::DraftImage, tr};
use makepad_widgets::*;

use super::control_row::{Capsules, Role, fit_labels};
use crate::{
    images::{self, Cache as ImageCache},
    style::{self, rgb, rgba},
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::widgets::*;
    use link::moly_kit_theme::*;
    use link::shaders::*;
    use crate::style::*;

    // Paint the control and its glyph from the same center. Empty Button labels
    // and SVG intrinsic bounds otherwise move the glyph off the visible axis.
    SendFace = <Button> {
        width: 44, height: 44
        padding: 0, margin: 0, spacing: 0
        text: ""
        icon_walk: {width: 0, height: 0, margin: 0}
        draw_bg: {
            instance enabled: 1.0
            instance busy: 0.0
            instance symbol: 0.0
            uniform base: (ARCO_ACCENT)
            uniform ink: #FFFFFF
            uniform idle: (ARCO_DISABLED)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                let c = self.rect_size * 0.5;
                sdf.circle(c.x, c.y, 17.0);
                let pressed = vec4(self.base.xyz * 0.92, self.base.w);
                sdf.fill(mix(self.idle, mix(self.base, pressed, self.down), self.enabled));
                if self.busy > 0.5 {
                    sdf.circle(c.x - 5.0, c.y, 1.55);
                    sdf.circle(c.x, c.y, 1.55);
                    sdf.circle(c.x + 5.0, c.y, 1.55);
                    sdf.fill(self.ink);
                } else if self.symbol < 0.5 {
                    sdf.move_to(c.x - 5.1, c.y - 0.1);
                    sdf.line_to(c.x, c.y - 5.2);
                    sdf.line_to(c.x + 5.1, c.y - 0.1);
                    sdf.stroke(self.ink, 1.3);
                    sdf.move_to(c.x, c.y - 5.2);
                    sdf.line_to(c.x, c.y + 6.1);
                    sdf.stroke(self.ink, 1.3);
                } else if self.symbol < 1.5 {
                    sdf.box(c.x - 5.5, c.y - 5.5, 11.0, 11.0, 1.5);
                    sdf.fill(self.ink);
                } else if self.symbol < 2.5 {
                    // The path fill supports convex shapes. Two mirrored halves
                    // keep the bolt visible and centered without SVG padding.
                    sdf.move_to(c.x + 1.6, c.y - 7.0);
                    sdf.line_to(c.x + 0.6, c.y + 1.5);
                    sdf.line_to(c.x - 5.8, c.y + 1.5);
                    sdf.close_path();
                    sdf.fill(self.ink);
                    sdf.move_to(c.x - 1.6, c.y + 7.0);
                    sdf.line_to(c.x - 0.6, c.y - 1.5);
                    sdf.line_to(c.x + 5.8, c.y - 1.5);
                    sdf.close_path();
                    sdf.fill(self.ink);
                } else {
                    sdf.box(c.x - 5.6, c.y - 4.9, 11.2, 1.65, 0.45);
                    sdf.box(c.x - 5.6, c.y - 0.825, 11.2, 1.65, 0.45);
                    sdf.box(c.x - 4.1, c.y + 3.25, 8.2, 1.65, 0.45);
                    sdf.fill(self.ink);
                }
                return sdf.result;
            }
        }
    }

    // "+": a disc like the ones of the bar, with the glyph painted from the same center.
    ComposerIcon = <Button> {
        width: 40, height: 44
        padding: 0, margin: 0, spacing: 0
        text: ""
        icon_walk: {width: 0, height: 0, margin: 0}
        draw_bg: {
            uniform fill: (ARCO_FILL)
            uniform press: (ARCO_PRESS)
            uniform glyph: (ARCO_TEXT)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                let c = self.rect_size * 0.5;
                sdf.circle(c.x, c.y, 17.0);
                sdf.fill(self.fill);
                sdf.circle(c.x, c.y, 17.0);
                sdf.fill(mix(#00000000, self.press, self.down));
                sdf.box(c.x - 6.6, c.y - 0.85, 13.2, 1.7, 0.42);
                sdf.box(c.x - 0.85, c.y - 6.6, 1.7, 13.2, 0.42);
                sdf.fill(self.glyph);
                return sdf.result;
            }
        }
    }

    // A capsule the user taps to open a sheet: the access mode or the model. The access mode
    // turns red when it relaxes safeguards.
    ComposerPill = <View> {
        width: Fit, height: 44
        padding: {left: 11, right: 11}
        spacing: 4
        align: {y: 0.5}
        cursor: Hand
        show_bg: true
        draw_bg: {
            color: (ARCO_FILL)
            instance hover: 0.0
            instance down: 0.0
            uniform press: (ARCO_PRESS)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                // The touch target stays 44 units high around the 34 of the capsule.
                sdf.box(0.0, 5.0, self.rect_size.x, 34.0, 8.5);
                sdf.fill_keep(self.color);
                sdf.fill(mix(#00000000, self.press, self.down));
                return sdf.result;
            }
        }
        animator: {
            hover = {
                default: off
                off = { from: {all: Forward {duration: 0.0}}, apply: { draw_bg: { hover: 0.0 } } }
                on = { from: {all: Forward {duration: 0.0}}, apply: { draw_bg: { hover: 1.0 } } }
            }
            down = {
                default: off
                off = { from: {all: Forward {duration: 0.18}}, apply: { draw_bg: { down: 0.0 } } }
                on = { from: {all: Forward {duration: 0.0}}, apply: { draw_bg: { down: 1.0 } } }
            }
        }
    }

    // The access mode: a shield and its short label. A row too narrow for the label keeps the
    // shield alone.
    ModePill = <ComposerPill> {
        icon = <Icon> {
            icon_walk: { width: 18, height: 18 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/shield.svg"), color: (ARCO_TEXT2) }
        }
        label_box = <View> {
            width: Fit, height: Fit
            label = <Label> {
                padding: 0
                draw_text: { color: (ARCO_TEXT2), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SUB) } }
            }
        }
    }

    // The model, muted after it the reasoning effort, and a chevron.
    ModelPill = <ComposerPill> {
        spacing: 4
        <View> {
            width: Fit, height: Fit
            spacing: 5
            align: {y: 0.5}
            label = <Label> {
                padding: 0
                draw_text: { color: (ARCO_TEXT), text_style: <ArcoStrong> { font_size: (ARCO_SIZE_SUB) } }
            }
            suffix_box = <View> {
                width: Fit, height: Fit
                suffix = <Label> {
                    padding: 0
                    draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SUB) } }
                }
            }
        }
        <View> {
            width: 12, height: 14
            show_bg: true
            draw_bg: {
                color: (ARCO_MUTED)
                fn pixel(self) -> vec4 {
                    let c = self.rect_size * 0.5;
                    let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                    sdf.move_to(c.x - 3.2, c.y - 1.6);
                    sdf.line_to(c.x, c.y + 1.4);
                    sdf.line_to(c.x + 3.2, c.y - 1.6);
                    sdf.stroke(self.color, 1.15);
                    return sdf.result;
                }
            }
        }
    }

    // The remove button of an attachment card: a white disc with a hairline and a cross in the
    // top right corner of what a finger can hit.
    RemoveBadge = <Button> {
        width: 40, height: 40
        padding: 0, margin: 0, spacing: 0
        text: ""
        icon_walk: {width: 0, height: 0, margin: 0}
        draw_bg: {
            uniform ink: (ARCO_TEXT)
            uniform rim: (ARCO_HAIRLINE_STRONG)
            uniform theme_surface_muted: (ARCO_SURFACE_MUTED)
            uniform theme_surface: (ARCO_SURFACE)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                let c = vec2(self.rect_size.x - 11.0, 11.0);
                sdf.circle(c.x, c.y, 10.0);
                sdf.fill_keep(mix(self.theme_surface, self.theme_surface_muted, self.down));
                sdf.stroke(self.rim, 0.7);
                sdf.move_to(c.x - 3.4, c.y - 3.4);
                sdf.line_to(c.x + 3.4, c.y + 3.4);
                sdf.move_to(c.x + 3.4, c.y - 3.4);
                sdf.line_to(c.x - 3.4, c.y + 3.4);
                sdf.stroke(self.ink, 1.2);
                return sdf.result;
            }
        }
    }

    // A picture card: the image with 12dp corners and a hairline.
    ThumbImage = <RoundImage> {
        width: 58, height: 58
        draw_bg: {
            radius: (ARCO_RADIUS_ROW)
            uniform rim: (ARCO_HAIRLINE)
            uniform theme_surface_muted: (ARCO_SURFACE_MUTED)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.5, 0.5, self.rect_size.x - 1.0, self.rect_size.y - 1.0, self.radius);
                let color = self.get_color();
                sdf.fill_keep(mix(self.theme_surface_muted, vec4(color.xyz, 1.0), color.w * self.opacity));
                sdf.stroke(self.rim, 0.7);
                return sdf.result;
            }
        }
    }

    // Kettu's image card: 58 units, its remove button over the top right corner.
    AttachedImage = <View> {
        visible: false
        width: 64, height: 64
        flow: Overlay
        cursor: Hand
        <View> {
            width: Fill, height: Fill
            align: {x: 0.0, y: 1.0}
            image = <ThumbImage> {}
        }
        <View> {
            width: Fill, height: Fill
            align: {x: 1.0, y: 0.0}
            remove = <RemoveBadge> {}
        }
    }

    // Kettu's file chip: a soft fill, a hairline, the file's name and a cross.
    FileChip = <View> {
        visible: false
        width: Fit, height: 28
        padding: {left: 8, right: 0}
        spacing: 5
        align: {y: 0.5}
        show_bg: true
        draw_bg: {
            color: (ARCO_SUBTLE)
            uniform rim: (ARCO_HAIRLINE)
            uniform radius: (ARCO_RADIUS_CONTROL)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.5, 0.5, self.rect_size.x - 1.0, self.rect_size.y - 1.0, self.radius);
                sdf.fill_keep(self.color);
                sdf.stroke(self.rim, 0.7);
                return sdf.result;
            }
        }
        <Icon> {
            icon_walk: { width: 16, height: 16 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/file.svg"), color: (ARCO_TEXT2) }
        }
        name = <Label> {
            padding: 0
            draw_text: { color: (ARCO_TEXT), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_TAG) } }
        }
        remove = <Button> {
            width: 36, height: 28
            // Reaches over the end of the name, so that a finger finds it.
            padding: {right: 7}, margin: {left: -10}
            spacing: 0
            text: ""
            align: {x: 1.0, y: 0.5}
            icon_walk: { width: 12, height: 12, margin: 0 }
            draw_icon: {
                svg_file: dep("crate://self/resources/icons/close.svg")
                color: (ARCO_MUTED)
                color_hover: (ARCO_TEXT)
                color_down: (ARCO_TEXT)
                color_focus: (ARCO_MUTED)
            }
            draw_bg: { fn pixel(self) -> vec4 { return vec4(0.); } }
        }
    }

    // The composer: a glass card over the end of the page, with its soft shadow inside its own
    // rectangle. Pictures, then file chips, then the text, then one row of controls.
    pub PromptInput = {{PromptInput}} {
        width: Fill, height: Fit
        flow: Down, spacing: 4
        padding: {top: 11, bottom: 10, left: 12, right: 12}
        mode_measure: {text_style: <ArcoRegular> {font_size: (ARCO_SIZE_SUB)}}
        name_measure: {text_style: <ArcoStrong> {font_size: (ARCO_SIZE_SUB)}}
        effort_measure: {text_style: <ArcoRegular> {font_size: (ARCO_SIZE_SUB)}}
        show_bg: true
        draw_bg: {
            color: (ARCO_COMPOSER)
            uniform rim: (ARCO_GLASS_RIM)
            uniform shadow: (ARCO_SHADOW)
            fn pixel(self) -> vec4 {
                let size = self.rect_size;
                let p = self.pos * size;
                let shade = Sdf2d::viewport(p);
                shade.box(6.0, 6.5, size.x - 12.0, size.y - 12.0, 13.0);
                let fall = clamp(1.0 - shade.shape / 6.0, 0.0, 1.0);
                let sdf = Sdf2d::viewport(p);
                sdf.clear(vec4(0.0, 0.0, 0.0, self.shadow.w * 0.8 * fall * fall));
                sdf.box(6.0, 5.0, size.x - 12.0, size.y - 11.0, 13.0);
                sdf.fill_keep(self.color);
                sdf.stroke(self.rim, 0.4);
                return sdf.result;
            }
        }
        images = <View> {
            visible: false
            width: Fill, height: Fit
            flow: Right, spacing: 8
            padding: {left: 4, right: 4}
            img0 = <AttachedImage> {}
            img1 = <AttachedImage> {}
            img2 = <AttachedImage> {}
            img3 = <AttachedImage> {}
        }
        files = <View> {
            visible: false
            width: Fill, height: Fit
            flow: RightWrap, spacing: 6
            padding: {left: 4, right: 4}
            file0 = <FileChip> {}
            file1 = <FileChip> {}
            file2 = <FileChip> {}
            more_box = <View> {
                visible: false
                width: Fit, height: 28
                align: {y: 0.5}
                more = <Label> {
                    padding: 0
                    draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_TAG) } }
                }
            }
        }
        editor = {{ComposerEditor}} <View> {
            width: Fill, height: Fit
            flow: Down
            text_input = <TextInput> {
                width: Fill
                height: Fit { min: 44, max: 148 }
                margin: 0
                padding: {top: 7, bottom: 5, left: 8, right: 8}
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
                    text_style: <ConversationBody> {}
                    fn get_color(self) -> vec4 {
                        return mix(self.color, self.color_empty, self.empty);
                    }
                }
                draw_selection: {
                    color: (ARCO_SELECTION)
                    color_hover: (ARCO_SELECTION)
                    color_focus: (ARCO_SELECTION)
                }
                draw_cursor: {
                    color: (ARCO_PRIMARY)
                }
            }
        }
        // One control row: "+", the access mode, the model against the right end, then a
        // separate Stop and the send button, always the last on the right.
        controls = <View> {
            width: Fill, height: 44
            flow: Right
            align: {y: 0.5}
            bar = <View> {
                width: Fill, height: 44
                flow: Right, spacing: 4
                align: {y: 0.5}
                plus = <ComposerIcon> {}
                mode = <ModePill> { visible: false }
                <View> { width: Fill, height: 1 }
                model = <ModelPill> { visible: false }
            }
            stop = <SendFace> {
                visible: false
                draw_bg: {symbol: 1.0, base: (ARCO_STOP), ink: (ARCO_ON_STOP)}
            }
            submit = <SendFace> {
                margin: 0
                enable_long_press: true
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

/// The look of the send button, Kettu's faces of the round button.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Face {
    /// Nothing to send: a grey disc with a grey arrow.
    Idle,
    Send,
    Steer,
    Queue,
    Stop,
    /// Stop while the turn is already stopping.
    StopIdle,
    /// A message is on its way: three dots.
    Busy,
}

impl Face {
    fn of(task: Task, enabled: bool, busy: bool) -> Self {
        match (task, enabled) {
            _ if busy => Self::Busy,
            (Task::Stop, true) => Self::Stop,
            (Task::Stop, false) => Self::StopIdle,
            (_, false) => Self::Idle,
            (Task::Send, true) => Self::Send,
            (Task::Steer, true) => Self::Steer,
            (Task::Queue, true) => Self::Queue,
        }
    }
}

/// Keep the draft editor focused through transcript gestures and composer actions.
#[derive(Live, Widget, LiveHook)]
struct ComposerEditor {
    #[deref]
    view: View,
}

impl Widget for ComposerEditor {
    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        self.view.draw_walk(cx, scope, walk)
    }

    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        let input = self.text_input(ids!(text_input));
        let area = input.area();
        if input.is_read_only()
            && matches!(event, Event::TouchUpdate(_) | Event::MouseDown(_) | Event::MouseMove(_))
        {
            return;
        }
        let bounds = area.rect(cx);
        let outside_release = match event {
            Event::MouseUp(up) => !bounds.contains(up.abs),
            Event::TouchUpdate(update) => {
                use makepad_widgets::makepad_platform::event::TouchState;
                !update.touches.is_empty()
                    && update.touches.iter().all(|touch| {
                        matches!(touch.state, TouchState::Stop) && !bounds.contains(touch.abs)
                    })
            }
            _ => false,
        };
        // Let the editor finish gestures it owns, even if a selection drag ends outside.
        if outside_release && cx.has_key_focus(area) && !cx.fingers.is_area_captured(area) {
            return;
        }
        self.view.handle_event(cx, event, scope);
    }
}

/// Attachment slots the composer shows before it counts the rest.
const IMAGE_SLOTS: usize = 4;
const FILE_SLOTS: usize = 3;

/// How far a finger may drift on the card and still have tapped it, a little over Android's 8.
const TAP_DRIFT: f64 = 10.0;

/// The composer's width before it was first drawn: a narrow phone's card.
const FALLBACK_WIDTH: f64 = 318.0;

/// The composer: attachments, text, the option capsules, and the send button.
#[derive(Live, Widget)]
pub struct PromptInput {
    #[deref]
    deref: View,

    #[rust]
    task: Task,
    #[live]
    mode_measure: DrawText,
    #[live]
    name_measure: DrawText,
    #[live]
    effort_measure: DrawText,
    #[rust]
    enabled: bool,
    /// A message is on its way, and the next one waits for its answer.
    #[rust]
    busy: bool,
    /// The face last applied to the send button.
    #[rust]
    face: Option<(Face, Task)>,
    /// The soft keyboard is up.
    #[rust]
    keyboard: bool,
    /// The text gives up the focus to take it again, which brings the keyboard back.
    #[rust]
    refocus: bool,
    /// The text takes the focus once it is on the screen.
    #[rust]
    edit_when_drawn: bool,
    /// The image ID and file path behind each attachment slot as last drawn, and how many files
    /// there were in all.
    #[rust]
    image_ids: Vec<String>,
    #[rust]
    file_paths: Vec<String>,
    #[rust]
    file_count: usize,
    /// Every shown picture has its texture, or failed: the slots need nothing more until the
    /// attachments change.
    #[rust]
    attachments_settled: bool,
    #[rust]
    thumbs: ImageCache,
    #[rust]
    thumbnails_changed: bool,
    #[rust]
    capsules: Capsules,
    /// The width and capsules the capsule labels were fitted for.
    #[rust]
    fitted: Option<(i64, Capsules)>,
}

const IMAGE_IDS: [&[LiveId]; IMAGE_SLOTS] = [ids!(img0), ids!(img1), ids!(img2), ids!(img3)];

/// Where the caret goes when the composer's text changes from `old` to `new` other than by
/// typing: it stays with the text it was in when something went in front of or after that
/// text, and goes to the end otherwise. Always on a character boundary of `new`.
fn caret_after_replace(old: &str, new: &str, caret: usize) -> usize {
    let caret = caret.min(old.len());
    let moved = if new.ends_with(old) {
        caret + (new.len() - old.len())
    } else if new.starts_with(old) {
        caret
    } else {
        new.len()
    };
    char_boundary(new, moved)
}

/// `index` within `text`, moved back to the start of the character it falls in.
fn char_boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}
const FILE_IDS: [&[LiveId]; FILE_SLOTS] = [ids!(file0), ids!(file1), ids!(file2)];

impl LiveHook for PromptInput {
    fn after_apply(&mut self, _: &mut Cx, apply: &mut Apply, _: usize, _: &[LiveNode]) {
        if matches!(apply.from, ApplyFrom::UpdateFromDoc { .. }) {
            // Repaint the controls without replacing the editor, cursor or draft.
            self.face = None;
            self.fitted = None;
            self.capsules.mode = None;
            self.attachments_settled = false;
        }
    }
}

impl Widget for PromptInput {
    fn set_text(&mut self, cx: &mut Cx, v: &str) {
        let input = self.text_input(ids!(text_input));
        let old = input.text();
        if old == v {
            return;
        }
        // The text input keeps its old byte offsets, which can fall inside a character of the
        // new text (a Chinese message put back in front of a short draft): place the caret on
        // a boundary at once, before anything slices the text with it.
        let caret = caret_after_replace(&old, v, input.cursor().index);
        input.set_text(cx, v);
        input.set_cursor(
            cx,
            makepad_widgets::makepad_draw::text::selection::Cursor {
                index: caret,
                prefer_next_row: false,
            },
            false,
        );
    }

    fn text(&self) -> String {
        self.text_input(ids!(text_input)).text()
    }

    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        // Makepad buttons claim keyboard focus on press. Tapping a composer
        // action must not terminate a live composition before the action fires.
        let editing = match event {
            Event::MouseDown(_) => true,
            Event::TouchUpdate(update) => update.touches.iter().any(|p| {
                matches!(p.state, makepad_platform::event::TouchState::Start)
            }),
            _ => false,
        }
        .then(|| self.text_input(ids!(text_input)).area())
        .filter(|area| !area.is_empty() && cx.has_key_focus(*area))
        .map(|area| (area, cx.keyboard_text_ime_dismissed()));
        self.deref.handle_event(cx, event, scope);
        if let Some((area, dismissed)) = editing
            && [ids!(stop), ids!(submit), ids!(plus)].into_iter().any(|id| {
                let button = self.widget(id).area();
                !button.is_empty() && cx.fingers.is_area_captured(button)
            })
        {
            cx.set_key_focus(area);
            // Restoring focus after a button press is not a request to undo Back.
            if dismissed {
                cx.keyboard.set_text_ime_dismissed();
            }
        }
        match event {
            Event::VirtualKeyboard(keyboard) => {
                self.keyboard = matches!(
                    keyboard,
                    VirtualKeyboardEvent::WillShow { .. } | VirtualKeyboardEvent::DidShow { .. }
                );
            }
            Event::KeyFocus(_) if std::mem::take(&mut self.refocus) => {
                self.text_input(ids!(text_input)).set_key_focus(cx);
            }
            _ => {}
        }
        // The controls and the text took theirs: the rest of the card belongs to the text. With a
        // picture on it that is half of the card.
        if let Hit::FingerUp(up) = event.hits(cx, self.deref.area())
            && up.is_over
            && !up.has_long_press_occurred
            && (up.abs - up.abs_start).length() < TAP_DRIFT
        {
            self.edit(cx);
        }
        // A thumbnail decoded in the background: draw again so the screen shows it.
        if let Event::Signal = event
            && self.thumbs.poll(cx)
        {
            self.thumbnails_changed = true;
            self.attachments_settled = false;
            self.redraw(cx);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        self.apply_face(cx);
        // The composer fills the tray: its width is the tray's inner width.
        let width = cx.turtle().inner_width();
        self.fit_capsules(cx, width);
        let step = self.deref.draw_walk(cx, scope, walk);
        if std::mem::take(&mut self.edit_when_drawn) {
            self.edit(cx);
        }
        step
    }
}

impl PromptInput {
    /// Puts the caret into the text and brings up the keyboard.
    fn edit(&mut self, cx: &mut Cx) {
        let input = self.text_input(ids!(text_input));
        if input.is_read_only() {
            return;
        }
        if cx.has_key_focus(input.area()) && !self.keyboard {
            // Put away without leaving the text, the keyboard comes back with the focus.
            self.refocus = true;
            cx.set_key_focus(Area::Empty);
        } else {
            input.set_key_focus(cx);
        }
    }

    fn apply_face(&mut self, cx: &mut Cx) {
        let face = Face::of(self.task, self.enabled, self.busy);
        if self.face == Some((face, self.task)) {
            return;
        }
        self.face = Some((face, self.task));
        let button = self.button(ids!(submit));
        let (base, ink) = match face {
            Face::Idle => (rgb(style::DISABLED), rgb(style::SURFACE)),
            Face::Send | Face::Busy | Face::Steer | Face::Queue => {
                (rgb(style::BLUE), style::fixed_color(0xFFFFFF, 1.0))
            }
            Face::Stop => style::stop_colors(),
            Face::StopIdle => (rgb(crate::style::SUBTLE), rgb(crate::style::GRAY)),
        };
        let symbol = match self.task {
            Task::Send => 0.0,
            Task::Stop => 1.0,
            Task::Steer => 2.0,
            Task::Queue => 3.0,
        };
        let enabled = f64::from(!matches!(face, Face::Idle | Face::StopIdle));
        let busy = f64::from(face == Face::Busy);
        let idle = base;
        button.apply_over(
            cx,
            live! {
                draw_bg: { symbol: (symbol), base: (base), ink: (ink), idle: (idle), enabled: (enabled), busy: (busy) }
            },
        );
        button.set_enabled(cx, self.enabled && !self.busy);
    }

    fn fit_capsules(&mut self, cx: &mut Cx, width: f64) {
        let width = if width > 1.0 { width } else { FALLBACK_WIDTH };
        let key = width.floor() as i64;
        if self
            .fitted
            .as_ref()
            .is_some_and(|(fitted, capsules)| *fitted == key && *capsules == self.capsules)
        {
            return;
        }
        let capsules = self.capsules.clone();
        let labels = fit_labels(width, &capsules, |role, text| {
            let draw = match role {
                Role::Mode => &self.mode_measure,
                Role::Model => &self.name_measure,
                Role::Effort => &self.effort_measure,
            };
            f64::from(draw.layout(cx, 0., 0., None, false, Align::default(), text).size_in_lpxs.width).ceil()
        });
        self.view(ids!(mode.label_box)).set_visible(cx, !labels.mode.is_empty());
        self.view(ids!(model.suffix_box)).set_visible(cx, !labels.effort.is_empty());
        style::set_label(cx, &self.label(ids!(mode.label)), &labels.mode);
        style::set_label(cx, &self.label(ids!(model.label)), &labels.model);
        style::set_label(cx, &self.label(ids!(model.suffix)), &labels.effort);
        self.fitted = Some((key, capsules));
    }

    /// The send button was tapped while enabled. What it means depends on [`Self::task`].
    pub fn submitted(&self, actions: &Actions) -> bool {
        self.enabled && !self.busy && self.button(ids!(submit)).clicked(actions)
    }

    /// The send button was held while it steers or queues: the user wants to choose.
    pub fn send_options_requested(&self, actions: &Actions) -> bool {
        self.enabled
            && !self.busy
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
        use makepad_widgets::text_input::TextInputAction;

        let input = self.text_input(ids!(text_input));
        let changed = actions
            .filter_widget_actions(input.widget_uid())
            .any(|action| matches!(action.cast_ref::<TextInputAction>(), TextInputAction::Changed(_)));
        changed.then(|| input.text())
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
            index: char_boundary(text, caret),
            prefer_next_row: false,
        };
        input.set_cursor(cx, cursor, false);
        input.set_key_focus(cx);
    }

    pub fn task(&self) -> Task {
        self.task
    }

    /// Sets the button's task and whether it accepts presses. `locked`: nothing can be written,
    /// because the drafts cannot be read or the conversation cannot go on. `busy`: a message is on
    /// its way and the button shows three dots; the next one can be written meanwhile.
    pub fn configure(&mut self, cx: &mut Cx, task: Task, enabled: bool, locked: bool, busy: bool) {
        if self.task != task || self.enabled != enabled || self.busy != busy {
            self.task = task;
            self.enabled = enabled;
            self.busy = busy;
            self.redraw(cx);
        }
        let input = self.text_input(ids!(text_input));
        if input.is_read_only() != locked {
            input.set_is_read_only(cx, locked);
            if locked {
                // Do not accept invisible native edits while Rust cannot commit them.
                release_focus(cx, input.area());
            }
        }
    }

    /// Shows the separate Stop beside a send that steers or queues.
    pub fn set_stop(&mut self, cx: &mut Cx, visible: bool, enabled: bool) {
        let stop = self.button(ids!(stop));
        stop.set_visible(cx, visible);
        stop.set_enabled(cx, enabled);
        let amount = if enabled { 1.0 } else { 0.0 };
        let idle = rgb(crate::style::SUBTLE);
        let ink = if enabled {
            style::stop_colors().1
        } else {
            rgb(crate::style::GRAY)
        };
        stop.apply_over(cx, live! { draw_bg: { enabled: (amount), idle: (idle), ink: (ink) } });
        self.capsules.stop = visible;
    }

    pub fn set_placeholder(&mut self, cx: &mut Cx, text: &str) {
        crate::style::set_placeholder(cx, &self.text_input(ids!(text_input)), text);
    }

    pub fn set_plus_visible(&mut self, cx: &mut Cx, visible: bool) {
        self.button(ids!(plus)).set_visible(cx, visible);
        self.capsules.plus = visible;
    }

    /// The access mode capsule: its value, drawn red on a red tint when it relaxes safeguards.
    pub fn set_mode(&mut self, cx: &mut Cx, mode: Option<(&str, bool)>) {
        let pill = self.view(ids!(mode));
        pill.set_visible(cx, mode.is_some());
        let shown = mode.map(|(label, danger)| {
            let label = match label {
                "Full access" | "Full Access" => tr!("完全访问", "Full access"),
                "Default" => tr!("默认", "Default"),
                "Read-only" => tr!("只读", "Read-only"),
                _ => label,
            };
            (label, danger)
        });
        if self.capsules.mode.as_ref().map(|(s, danger)| (s.as_str(), *danger)) == shown {
            return;
        }
        if let Some((_, danger)) = mode {
            let changed_tone = self
                .capsules
                .mode
                .as_ref()
                .is_none_or(|(_, was)| *was != danger);
            if changed_tone {
                let (ink, fill) = if danger {
                    (rgb(style::RED), rgb(style::RED_SOFT))
                } else {
                    (rgb(style::TEXT2), rgba(style::GRAY, 0.14))
                };
                pill.apply_over(cx, live! { draw_bg: { color: (fill) } });
                pill.widget(ids!(icon))
                    .apply_over(cx, live! { draw_icon: { color: (ink) } });
                pill.label(ids!(label))
                    .apply_over(cx, live! { draw_text: { color: (ink) } });
            }
        }
        self.capsules.mode = shown.map(|(s, danger)| (s.to_owned(), danger));
    }

    /// The model capsule: the model's name and, muted after it, the reasoning effort.
    pub fn set_model(&mut self, cx: &mut Cx, model: Option<(&str, Option<&str>)>) {
        self.view(ids!(model)).set_visible(cx, model.is_some());
        let shown = model.map(|(name, effort)| (name, effort.map(|level| match level {
            "Low" => tr!("低", "Low"),
            "Medium" => tr!("中等", "Medium"),
            "High" => tr!("高", "High"),
            "Extra high" | "Xhigh" => tr!("极高", "Extra high"),
            _ => level,
        })));
        let previous = self.capsules.model.as_ref().map(|(name, effort)| (name.as_str(), effort.as_deref()));
        if previous != shown {
            self.capsules.model = shown.map(|(name, effort)| (name.to_owned(), effort.map(str::to_owned)));
        }
    }

    /// Shows the attached host files and phone images, or hides their rows when there are none.
    /// Nothing is looked up again while the same attachments are shown with every picture
    /// decoded: a picture's cache key hashes all of its data.
    pub fn set_attachments(&mut self, cx: &mut Cx, files: &[String], images: &[DraftImage]) {
        let same_images = self.image_ids.len() == images.len()
            && self
                .image_ids
                .iter()
                .zip(images)
                .all(|(id, image)| *id == image.id);
        let same_files = self.file_count == files.len()
            && self.file_paths.iter().zip(files).all(|(a, b)| a == b);
        if same_images && same_files && self.attachments_settled {
            return;
        }
        self.file_count = files.len();
        self.view(ids!(images)).set_visible(cx, !images.is_empty());
        self.view(ids!(files)).set_visible(cx, !files.is_empty());
        self.image_ids = images.iter().map(|image| image.id.clone()).collect();
        let mut settled = true;
        for (index, slot) in IMAGE_IDS.iter().enumerate() {
            let view = self.view(slot);
            let image = images.get(index);
            view.set_visible(cx, image.is_some());
            let Some(image) = image else {
                // A hidden slot draws nothing, so it lets go of the texture it showed here.
                super::messages::release_picture(cx, &view.image(ids!(image)));
                continue;
            };
            let key = images::content_key(&format!("draft/{}", image.id), &image.data);
            let decoded = self
                .thumbs
                .get(&key, images::THUMB_SIDE, || Some(image.data.as_ref()));
            settled &= decoded.is_some() || !self.thumbs.pending(&key);
            let picture = view.image(ids!(image));
            match decoded {
                Some(decoded) => {
                    // Square cards show the middle of the picture.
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
                        live! { draw_bg: { image_scale: (scale), image_pan: (pan), opacity: 1.0 } },
                    );
                }
                // The card's soft fill shows until the picture is decoded.
                None => {
                    super::messages::release_picture(cx, &picture);
                    picture.apply_over(cx, live! { draw_bg: { opacity: 0.0 } });
                }
            }
        }
        self.attachments_settled = settled;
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

fn release_focus(cx: &mut Cx, area: Area) {
    if !area.is_empty() && cx.has_key_focus(area) {
        cx.set_key_focus(Area::Empty);
        cx.hide_text_ime();
    }
}

impl PromptInputRef {
    pub fn take_thumbnails_changed(&self) -> bool {
        self.borrow_mut().is_some_and(|mut p| std::mem::take(&mut p.thumbnails_changed))
    }

    /// See [`PromptInput::configure`].
    pub fn configure(&self, cx: &mut Cx, task: Task, enabled: bool, locked: bool, busy: bool) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.configure(cx, task, enabled, locked, busy);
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

    pub fn release_editor_focus(&self, cx: &mut Cx) {
        release_focus(cx, self.text_input(ids!(text_input)).area());
    }

    /// The user is writing here.
    pub fn is_edited(&self, cx: &Cx) -> bool {
        let area = self.text_input(ids!(text_input)).area();
        !area.is_empty() && cx.has_key_focus(area)
    }

    /// The user goes on writing here once the composer is on the screen.
    pub fn edit_when_drawn(&self) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.edit_when_drawn = true;
        }
    }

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

    /// Text put in front of a short draft must not leave the caret inside a character: the text
    /// input slices its text at the caret.
    #[test]
    fn the_caret_lands_on_a_character_after_the_text_changes() {
        let new = "甲\n\nx";
        assert_eq!(caret_after_replace("x", new, 1), new.len());
        assert_eq!(caret_after_replace("ab", "甲\n\nab", 1), 6);
        assert!("甲\n\nab".is_char_boundary(6));
        // Something added after the text leaves the caret where it was.
        assert_eq!(caret_after_replace("abc", "abc @src/a.rs ", 2), 2);
        // Another text altogether: the end.
        assert_eq!(caret_after_replace("abc", "甲乙", 1), "甲乙".len());
        assert_eq!(char_boundary("甲乙", 4), 3);
        assert_eq!(char_boundary("甲乙", 99), 6);
    }

    #[test]
    fn long_labels_end_in_an_ellipsis() {
        assert_eq!(shorten("gpt-5.2-codex", 22), "gpt-5.2-codex");
        assert_eq!(shorten("一二三四五六", 4), "一二三…");
    }

    #[test]
    fn the_send_button_takes_kettus_faces() {
        assert_eq!(Face::of(Task::Send, false, false), Face::Idle);
        assert_eq!(Face::of(Task::Send, true, false), Face::Send);
        assert_eq!(Face::of(Task::Steer, true, false), Face::Steer);
        assert_eq!(Face::of(Task::Queue, true, false), Face::Queue);
        assert_eq!(Face::of(Task::Stop, true, false), Face::Stop);
        assert_eq!(Face::of(Task::Stop, false, false), Face::StopIdle);
        // A message on its way shows the dots whatever the button would do next.
        assert_eq!(Face::of(Task::Send, false, true), Face::Busy);
        assert_eq!(Face::of(Task::Stop, true, true), Face::Busy);
    }
}
