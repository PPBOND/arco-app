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
// The caret is reported, and the text can be replaced at it, for the `@` menu. The tray around
// the composer shows the computer, the project, the tightest plan limit and how full the
// context is, and folds its footer while the soft keyboard is up.

use arco_mobile_core::{
    proto::{AgentInfo, RateLimit, ThreadUsage},
    session::{DraftImage, Link},
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    images::{self, Cache as ImageCache},
    style::{self, rgb, rgba},
    text,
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
            uniform base: (ARCO_PRIMARY_SOFT)
            uniform ink: (ARCO_PRIMARY_INK)
            uniform idle: (ARCO_PRESS)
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
                    sdf.stroke(self.ink, 1.65);
                    sdf.move_to(c.x, c.y - 5.2);
                    sdf.line_to(c.x, c.y + 6.1);
                    sdf.stroke(self.ink, 1.65);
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

    ComposerIcon = <Button> {
        width: 40, height: 44
        padding: 0, margin: 0, spacing: 0
        text: ""
        icon_walk: {width: 0, height: 0, margin: 0}
        draw_bg: {
            uniform press: (ARCO_HOVER)
            uniform glyph: (ARCO_TEXT2)
            uniform pressed_glyph: (ARCO_TEXT)
            uniform radius: (ARCO_RADIUS_CONTROL)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 3.0, self.rect_size.x, self.rect_size.y - 6.0, self.radius);
                sdf.fill(mix(#00000000, self.press, self.down));
                let c = self.rect_size * 0.5;
                sdf.box(c.x - 6.7, c.y - 0.9, 13.4, 1.8, 0.55);
                sdf.box(c.x - 0.9, c.y - 6.7, 1.8, 13.4, 0.55);
                sdf.fill(mix(self.glyph, self.pressed_glyph, self.down));
                return sdf.result;
            }
        }
    }

    // A bare capsule the user taps to open a sheet: the access mode or the model. Transparent
    // at rest (the access mode tints it red when it relaxes safeguards), softly filled while
    // pressed, like Kettu's composer controls.
    ComposerPill = <View> {
        width: Fit, height: 44
        padding: {left: 11, right: 11}
        spacing: 4
        align: {y: 0.5}
        cursor: Hand
        show_bg: true
        draw_bg: {
            color: #00000000
            instance hover: 0.0
            instance down: 0.0
            uniform press: (ARCO_HOVER)
            uniform radius: (ARCO_RADIUS_CONTROL)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                // Keep the 44-unit target even when only the shield remains.
                sdf.box(3.0, 5.0, self.rect_size.x - 6.0, 34.0, self.radius);
                sdf.fill(mix(self.color, self.press, self.down));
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
                off = { from: {all: Forward {duration: 0.14}}, apply: { draw_bg: { down: 0.0 } } }
                on = { from: {all: Forward {duration: 0.0}}, apply: { draw_bg: { down: 1.0 } } }
            }
        }
    }

    // The access mode: Kettu's shield and short label. A row too narrow for the label keeps the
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
                draw_text: { color: (ARCO_TEXT2), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_SECTION) } }
            }
        }
    }

    // The model, muted after it the reasoning effort, and a chevron.
    ModelPill = <ComposerPill> {
        padding: {left: 3, right: 3}
        spacing: 4
        draw_bg: {radius: 5.0}
        <View> {
            width: Fit, height: Fit
            spacing: 5
            align: {y: 0.5}
            label = <Label> {
                padding: 0
                draw_text: { color: (ARCO_TEXT), text_style: <THEME_FONT_BOLD> { font_size: (ARCO_SIZE_PILL) } }
            }
            suffix_box = <View> {
                width: Fit, height: Fit
                suffix = <Label> {
                    padding: 0
                    draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_PILL) } }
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

    // Kettu's remove button of an attachment card: a white disc with a hairline and a cross.
    RemoveBadge = <Button> {
        width: 22, height: 22
        padding: 0, margin: 0
        text: ""
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 9, height: 9, margin: 0 }
        draw_icon: {
            svg_file: dep("crate://self/resources/icons/close.svg")
            color: (ARCO_TEXT)
            color_hover: (ARCO_TEXT)
            color_down: (ARCO_TEXT)
            color_focus: (ARCO_TEXT)
        }
        draw_bg: {
            uniform rim: (ARCO_HAIRLINE_STRONG)
            uniform theme_surface_muted: (ARCO_SURFACE_MUTED)
            uniform theme_surface: (ARCO_SURFACE)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                let c = self.rect_size * 0.5;
                sdf.circle(c.x, c.y, 10.0);
                sdf.fill_keep(mix(self.theme_surface, self.theme_surface_muted, self.down));
                sdf.stroke(self.rim, 0.7);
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
            icon_walk: { width: 9, height: 13 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/file.svg"), color: (ARCO_TEXT2) }
        }
        name = <Label> {
            padding: 0
            draw_text: { color: (ARCO_TEXT), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_TAG) } }
        }
        remove = <Button> {
            width: 26, height: 26
            padding: 0, margin: 0
            text: ""
            align: {x: 0.5, y: 0.5}
            icon_walk: { width: 9, height: 9, margin: 0 }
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

    // Kettu's composer card: white, 25dp corners, a hairline and a soft contact shadow in the
    // last 1.5 units of its own rectangle. Pictures, then file chips, then the text, then one
    // row of controls.
    pub PromptInput = {{PromptInput}} {
        width: Fill, height: Fit
        flow: Down, spacing: 4
        padding: {top: 6, bottom: 4, left: 6, right: 6}
        mode_measure: {text_style: <THEME_FONT_REGULAR> {font_size: (ARCO_SIZE_SECTION)}}
        name_measure: {text_style: <THEME_FONT_BOLD> {font_size: (ARCO_SIZE_PILL)}}
        effort_measure: {text_style: <THEME_FONT_REGULAR> {font_size: (ARCO_SIZE_PILL)}}
        show_bg: true
        draw_bg: {
            color: (ARCO_COMPOSER)
            uniform radius: (ARCO_RADIUS_FIELD)
            uniform rim: (ARCO_HAIRLINE)
            fn pixel(self) -> vec4 {
                let size = self.rect_size;
                let p = self.pos * size;
                let shade = Sdf2d::viewport(p);
                shade.box(0.5, 1.5, size.x - 1.0, size.y - 2.0, self.radius);
                let k = clamp(1.0 - shade.shape * 0.7, 0.0, 1.0);
                let sdf = Sdf2d::viewport(p);
                sdf.clear(vec4(0.0, 0.0, 0.0, 0.025 * k * k));
                sdf.box(0.5, 0.5, size.x - 1.0, size.y - 2.0, self.radius);
                sdf.fill_keep(self.color);
                sdf.stroke(self.rim, 0.7);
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
                    draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: (ARCO_SIZE_TAG) } }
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
        // Kettu's one control row: "+", the access mode, the model against the right end,
        // then a separate Stop and the send button, always the last on the right.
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

    // Kettu's concentric composer tray: a 30dp grey tray around the 25dp white card, with a
    // footer row of the computer, the project and the meters under it. One quad draws the tray
    // and its soft shadow, which fills this view's padding around the tray; the inset in the
    // shader is that padding. Defined after the composer it holds: the DSL only looks back.
    pub ComposerTray = {{ComposerTray}} {
        width: Fill, height: Fit
        padding: {left: 8, right: 8, top: 4, bottom: 8}
        show_bg: true
        draw_bg: {
            color: (ARCO_TRAY)
            uniform radius: (ARCO_RADIUS_TRAY)
            uniform rim: (ARCO_HAIRLINE)
            fn pixel(self) -> vec4 {
                let size = self.rect_size;
                let p = self.pos * size;
                let w = size.x - 16.0;
                let h = size.y - 12.0;
                let shade = Sdf2d::viewport(p);
                shade.box(8.0, 5.5, w, h, self.radius);
                let k = clamp(1.0 - shade.shape / 7.0, 0.0, 1.0);
                let sdf = Sdf2d::viewport(p);
                sdf.clear(vec4(0.0, 0.0, 0.0, 0.025 * k * k));
                sdf.box(8.0, 4.0, w, h, self.radius);
                sdf.fill_keep(self.color);
                sdf.stroke(self.rim, 0.7);
                return sdf.result;
            }
        }
        tray = <View> {
            width: Fill, height: Fit
            flow: Down
            padding: {left: 4, right: 4, top: 4, bottom: 0}
            prompt = <PromptInput> {}
            footer = <View> {
                width: Fill, height: 32
                padding: {left: 8, right: 8}
                spacing: 10
                align: {y: 0.5}
                host_box = <View> {
                    width: Fit, height: Fit
                    spacing: 5
                    align: {y: 0.5}
                    // The computer, with its connection signal at the top right.
                    <View> {
                        width: 17, height: 16
                        flow: Overlay
                        <View> {
                            width: Fill, height: Fill
                            align: {x: 0.5, y: 0.5}
                            <Icon> {
                                icon_walk: { width: 14, height: 14 }
                                draw_icon: { svg_file: dep("crate://self/resources/icons/computer.svg"), color: (ARCO_ICON) }
                            }
                        }
                        <View> {
                            width: Fill, height: Fill
                            align: {x: 1.0, y: 0.0}
                            signal = <SignalDot> {}
                        }
                    }
                    host = <Label> {
                        padding: 0
                        draw_text: { color: (ARCO_TEXT2), text_style: <ConversationBody> { font_size: (ARCO_SIZE_META), line_spacing: 1.2 } }
                    }
                    // Through a relay: the round trip to the computer.
                    latency_box = <View> {
                        visible: false
                        width: Fit, height: Fit
                        latency = <Label> {
                            padding: 0
                            draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: (ARCO_SIZE_META), line_spacing: 1.2 } }
                        }
                    }
                }
                project_box = <View> {
                    width: Fit, height: Fit
                    spacing: 5
                    align: {y: 0.5}
                    <Icon> {
                        icon_walk: { width: 14, height: 14 }
                        draw_icon: { svg_file: dep("crate://self/resources/icons/folder.svg"), color: (ARCO_ICON) }
                    }
                    project = <Label> {
                        padding: 0
                        draw_text: { color: (ARCO_TEXT2), text_style: <ConversationBody> { font_size: (ARCO_SIZE_META), line_spacing: 1.2 } }
                    }
                }
                <View> { width: Fill, height: 1 }
                // While the computer is not reachable: Kettu's connection badge.
                link_badge = <View> {
                    visible: false
                    width: Fit, height: 22
                    padding: {left: 7, right: 8}
                    spacing: 6
                    align: {y: 0.5}
                    show_bg: true
                    draw_bg: {
                        color: (ARCO_PRESS)
                        fn pixel(self) -> vec4 {
                            let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                            sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.rect_size.y * 0.25);
                            sdf.fill(self.color);
                            return sdf.result;
                        }
                    }
                    badge_dot = <SignalDot> { width: 7, height: 7 }
                    badge_text = <Label> {
                        padding: 0
                        draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_BOLD> { font_size: 8.6 } }
                    }
                }
                // While it is: the tightest plan limit and how full the context is.
                meters = <View> {
                    width: Fit, height: Fit
                    spacing: 8
                    align: {y: 0.5}
                    limit_box = <View> {
                        visible: false
                        width: Fit, height: Fit
                        spacing: 5
                        align: {y: 0.5}
                        limit_ring = <LimitRing> {}
                        <View> {
                            width: Fit, height: Fit
                            spacing: 3
                            align: {y: 0.5}
                            limit_window = <Label> {
                                padding: 0
                                draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: (ARCO_SIZE_META), line_spacing: 1.2 } }
                            }
                            limit_percent = <Label> {
                                padding: 0
                                draw_text: { color: (ARCO_TEXT2), text_style: <ConversationBody> { font_size: (ARCO_SIZE_META), line_spacing: 1.2 } }
                            }
                        }
                    }
                    context_box = <View> {
                        visible: false
                        width: Fit, height: Fit
                        spacing: 5
                        align: {y: 0.5}
                        context_pie = <ContextPie> {}
                        context_percent = <Label> {
                            padding: 0
                            draw_text: { color: (ARCO_TEXT2), text_style: <ConversationBody> { font_size: (ARCO_SIZE_META), line_spacing: 1.2 } }
                        }
                    }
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

// Fixed widths in the control row above. The spacer is a fourth child of
// the bar, with a gap on each side. The trailing buttons have no margins.
const CARD_PADDING: f64 = 12.;
const PLUS_WIDTH: f64 = 40.;
const ACTION_WIDTH: f64 = 44.;
const MODE_WIDTH: f64 = 40.;
const MODEL_CHROME: f64 = 22.; // 6 padding, 12 chevron, 4 gap
const BAR_GAP: f64 = 4.;

/// The composer's width before it was first drawn: a narrow phone's card.
const FALLBACK_WIDTH: f64 = 318.0;

/// What the access mode and model capsules say, before fitting them to the row.
#[derive(Debug, Clone, Default, PartialEq)]
struct Capsules {
    mode: Option<(String, bool)>,
    model: Option<(String, Option<String>)>,
    plus: bool,
    stop: bool,
}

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
    /// A message is on its way and the text waits, locked, for the answer.
    #[rust]
    busy: bool,
    /// The face last applied to the send button.
    #[rust]
    face: Option<(Face, Task)>,
    /// Whether the text was last drawn locked, in muted ink.
    #[rust]
    locked: Option<bool>,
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
            self.locked = None;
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
        self.deref.draw_walk(cx, scope, walk)
    }
}

impl PromptInput {
    fn apply_face(&mut self, cx: &mut Cx) {
        let face = Face::of(self.task, self.enabled, self.busy);
        if self.face == Some((face, self.task)) {
            return;
        }
        self.face = Some((face, self.task));
        let button = self.button(ids!(submit));
        let (base, ink) = match face {
            Face::Idle => (rgba(0x000000, 0.06), rgb(style::ARCO_DISABLED)),
            Face::Send | Face::Busy | Face::Steer | Face::Queue => {
                (rgb(style::ARCO_PRIMARY_SOFT), rgb(style::ARCO_PRIMARY_INK))
            }
            Face::Stop => style::stop_colors(),
            Face::StopIdle => (rgb(0xF1F3F6), rgb(0x8F99A6)),
        };
        let symbol = match self.task {
            Task::Send => 0.0,
            Task::Stop => 1.0,
            Task::Steer => 2.0,
            Task::Queue => 3.0,
        };
        let enabled = f64::from(!matches!(face, Face::Idle | Face::StopIdle));
        let busy = f64::from(face == Face::Busy);
        let idle = if face == Face::StopIdle {
            base
        } else {
            rgba(0x000000, 0.06)
        };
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

    /// Sets the button's task and whether it accepts presses, and locks the text while a send
    /// is unresolved. `busy` says the send is still on its way: the button shows three dots.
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
                // The receipt owns the draft until delivery is resolved. Do not
                // accept invisible native edits while Rust cannot commit them.
                release_focus(cx, input.area());
            }
        }
        // Text waiting for its answer reads muted, like Kettu's message on its way.
        if self.locked != Some(locked) {
            self.locked = Some(locked);
            let ink = rgb(if locked {
                style::ARCO_MUTED
            } else {
                style::ARCO_TEXT
            });
            input.apply_over(
                cx,
                live! { draw_text: { color: (ink), color_hover: (ink), color_focus: (ink) } },
            );
        }
    }

    /// Shows the separate Stop beside a send that steers or queues.
    pub fn set_stop(&mut self, cx: &mut Cx, visible: bool, enabled: bool) {
        let stop = self.button(ids!(stop));
        stop.set_visible(cx, visible);
        stop.set_enabled(cx, enabled);
        let amount = if enabled { 1.0 } else { 0.0 };
        let idle = rgb(0xF1F3F6);
        let ink = if enabled {
            style::stop_colors().1
        } else {
            rgb(0x8F99A6)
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
                    (rgb(style::ARCO_DANGER), rgb(style::ARCO_DANGER_SOFT))
                } else {
                    (rgb(style::ARCO_TEXT2), vec4(0.0, 0.0, 0.0, 0.0))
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

#[derive(Clone, Copy)]
enum Role {
    Mode,
    Model,
    Effort,
}

#[derive(Default, Debug)]
struct Labels {
    mode: String,
    model: String,
    effort: String,
}

/// Fit the actual font advances. Always reserve both actions and the permission
/// icon. Keep settings readable as whole labels and ellipsize only the model.
fn fit_labels(width: f64, c: &Capsules, mut measure: impl FnMut(Role, &str) -> f64) -> Labels {
    let mut room = width - CARD_PADDING - ACTION_WIDTH - 2.; // pixel rounding
    if c.stop {
        room -= ACTION_WIDTH;
    }
    if c.plus {
        room -= PLUS_WIDTH + BAR_GAP;
    }
    if c.mode.is_some() {
        room -= MODE_WIDTH + BAR_GAP;
    }
    let mut labels = Labels::default();
    if let Some((name, effort)) = &c.model {
        room -= MODEL_CHROME + BAR_GAP;
        let model = text::one_line(name, 64);
        let full = measure(Role::Model, &model);
        if let Some(level) = effort.as_deref().and_then(control_label) {
            let cost = 5. + measure(Role::Effort, &level);
            if room - cost >= full.min(76.) {
                labels.effort = level;
                room -= cost;
            }
        }
        if full <= room {
            labels.model = model;
            room -= full;
        } else {
            // Bound the search even for a host-supplied name of arbitrary length.
            let mut lo = 0;
            let mut hi = columns_of(&model);
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                let candidate = text::one_line(&model, mid);
                if measure(Role::Model, &candidate) <= room {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            labels.model = text::one_line(&model, lo);
            return labels;
        }
    }
    if let Some((mode, _)) = &c.mode
        && let Some(label) = control_label(mode)
        && measure(Role::Mode, &label) + BAR_GAP <= room
    {
        labels.mode = label;
    }
    labels
}

// A host label may contain line breaks. Use the very same single line for
// measurement and display, without truncating a permission or effort level.
fn control_label(raw: &str) -> Option<String> {
    let mut result = String::new();
    let mut columns = 0;
    for word in raw.split_whitespace() {
        if !result.is_empty() {
            columns += 1;
            result.push(' ');
        }
        for ch in word.chars() {
            columns += if ch.is_ascii() { 1 } else { 2 };
            if columns > 16 {
                return None;
            }
            result.push(ch);
        }
    }
    (!result.is_empty()).then_some(result)
}

fn columns_of(text: &str) -> usize {
    text.trim()
        .chars()
        .map(|ch| if ch.is_ascii() { 1 } else { 2 })
        .sum()
}

/// The width of one column of `font_pt` text, as [`text::columns`] measures it.
fn column_width(font_pt: f64) -> f64 {
    font_pt * 4.0 / 3.0 * 0.56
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

    pub fn set_text_at(&self, cx: &mut Cx, text: &str, caret: usize) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.set_text_at(cx, text, caret);
        }
    }

    pub fn task(&self) -> Task {
        self.borrow().map(|inner| inner.task()).unwrap_or_default()
    }
}

// --- the tray -----------------------------------------------------------------------------

/// How the tray shows the connection, like Kettu's signal dot and badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrayLink {
    #[default]
    Online,
    Connecting,
    Reconnecting,
    Offline,
    /// The computer refused this device.
    Refused,
}

impl TrayLink {
    pub fn of(link: &Link) -> Self {
        match link {
            Link::Ready => Self::Online,
            Link::Connecting { attempt: 0 } => Self::Connecting,
            Link::Connecting { .. } => Self::Reconnecting,
            Link::Offline { .. } => Self::Offline,
            Link::Rejected => Self::Refused,
        }
    }

    /// The badge's text, ink and fill, and the dot's colour.
    fn badge(self) -> (&'static str, u32, Vec4, u32) {
        match self {
            Self::Online => (
                tr!("在线", "Online"),
                style::ARCO_ONLINE,
                rgb(style::ARCO_SUCCESS_TINT),
                style::ARCO_ONLINE,
            ),
            Self::Connecting => (
                tr!("连接中…", "Connecting…"),
                style::ARCO_PRIMARY_INK,
                rgb(style::ARCO_PRIMARY_SOFT),
                0x0060E2,
            ),
            Self::Reconnecting => (
                tr!("重新连接中…", "Reconnecting…"),
                style::ARCO_WARNING,
                rgb(style::ARCO_WARNING_BG),
                style::ARCO_WARNING,
            ),
            Self::Offline => (
                tr!("离线", "Offline"),
                style::ARCO_MUTED,
                rgba(0x000000, 0.06),
                style::ARCO_MUTED,
            ),
            Self::Refused => (
                tr!("已拒绝", "Refused"),
                style::ARCO_DANGER,
                rgb(style::ARCO_DANGER_SOFT),
                style::ARCO_DANGER,
            ),
        }
    }
}

/// The tightest plan limit of the agent: its window's short name and the share used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitMeter {
    pub window: String,
    pub percent: u32,
}

/// What the tray's footer shows: the computer and, through a relay, the round trip to it, the
/// project, and on the right the connection badge, or the tightest plan limit and how full the
/// context is.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TrayFooter {
    pub host: String,
    /// The round trip to the computer in whole milliseconds, given on a relay route.
    pub latency_ms: Option<u64>,
    pub project: Option<String>,
    pub link: TrayLink,
    pub limit: Option<LimitMeter>,
    /// Percent of the model's context in use.
    pub context: Option<u32>,
}

impl TrayFooter {
    /// The round trip the footer shows: only while the computer is online.
    fn shown_latency(&self) -> Option<u64> {
        self.latency_ms.filter(|_| self.link == TrayLink::Online)
    }
}

/// The most columns of the computer's and the project's names in the footer.
const HOST_COLUMNS: usize = 12;
const PROJECT_COLUMNS: usize = 14;
/// Units of the footer that are not its content: the tray's inset and its and the footer's
/// padding. Then the room between the footer's parts, the computer's mark with its signal and
/// the folder (each with the gap to its name), a meter's mark with its gap, and the connection
/// badge's padding, dot and gap.
const FOOTER_CHROME: f64 = 40.0;
const FOOTER_SPACING: f64 = 10.0;
const HOST_MARK: f64 = 22.0;
const PROJECT_MARK: f64 = 20.0;
const METER_MARK: f64 = 20.0;
const BADGE_CHROME: f64 = 28.0;
/// `ARCO_SIZE_META`, the footer's text, and the badge's.
const META_PT: f64 = 9.0;
const BADGE_PT: f64 = 8.6;
/// The tray's width before it is first laid out.
const FALLBACK_TRAY_WIDTH: f64 = 360.0;

/// The tray around the composer. It folds its footer while the soft keyboard is up, like
/// Kettu's, so the conversation keeps the room.
#[derive(Live, Widget)]
pub struct ComposerTray {
    #[deref]
    view: View,
    #[rust]
    folded: bool,
    /// The footer as last applied.
    #[rust]
    footer: Option<TrayFooter>,
    /// The tray's width, rounded, that the names in [`Self::footer`] were last fitted to.
    #[rust]
    names_fit: Option<i64>,
}

impl LiveHook for ComposerTray {
    fn after_apply(&mut self, cx: &mut Cx, apply: &mut Apply, _: usize, _: &[LiveNode]) {
        if matches!(apply.from, ApplyFrom::UpdateFromDoc { .. }) {
            self.footer = None;
            self.names_fit = None;
            if self.folded {
                self.folded = false;
                self.fold(cx, true);
            }
        }
    }
}

impl Widget for ComposerTray {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        if let Event::VirtualKeyboard(keyboard) = event {
            let folded = matches!(
                keyboard,
                VirtualKeyboardEvent::WillShow { .. } | VirtualKeyboardEvent::DidShow { .. }
            );
            self.fold(cx, folded);
        }
        self.view.handle_event(cx, event, scope);
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let width = cx.peek_walk_turtle(walk).size.x;
        self.fit_names(cx, width);
        self.view.draw_walk(cx, scope, walk)
    }
}

impl ComposerTray {
    /// Shortens the computer's and the project's names to the room the rest of the footer
    /// leaves at the tray's `width`, only when the footer or the width changed.
    fn fit_names(&mut self, cx: &mut Cx, width: f64) {
        let width = if width > 1.0 {
            width
        } else {
            FALLBACK_TRAY_WIDTH
        };
        let key = width.round() as i64;
        if self.names_fit == Some(key) {
            return;
        }
        let Some(footer) = self.footer.as_ref() else {
            return;
        };
        let (host_columns, project_columns, latency) = name_columns(width, footer);
        self.view(ids!(footer.latency_box)).set_visible(cx, latency);
        style::set_label(
            cx,
            &self.label(ids!(footer.host)),
            &text::one_line(&footer.host, host_columns),
        );
        if let Some(project) = &footer.project {
            style::set_label(
                cx,
                &self.label(ids!(footer.project)),
                &text::one_line(project, project_columns),
            );
        }
        self.names_fit = Some(key);
    }

    fn fold(&mut self, cx: &mut Cx, folded: bool) {
        if self.folded == folded {
            return;
        }
        self.folded = folded;
        self.view(ids!(footer)).set_visible(cx, !folded);
        // Folded, the card keeps Kettu's 5-unit band of tray under it.
        let bottom = if folded { 5.0 } else { 0.0 };
        self.view(ids!(tray))
            .apply_over(cx, live! { padding: { bottom: (bottom) } });
        self.redraw(cx);
    }

    /// Shows `footer`, setting only what changed since it was last shown. The names follow when
    /// the tray draws, fitted to its width.
    pub fn set_footer(&mut self, cx: &mut Cx, footer: TrayFooter) {
        if self.footer.as_ref() == Some(&footer) {
            return;
        }
        self.names_fit = None;
        self.view(ids!(footer.project_box))
            .set_visible(cx, footer.project.is_some());
        let latency = footer.shown_latency();
        if let Some(ms) = latency {
            style::set_label(cx, &self.label(ids!(footer.latency)), &latency_label(ms));
        }
        let online = footer.link == TrayLink::Online;
        let old_link = self.footer.as_ref().map(|old| old.link);
        if old_link != Some(footer.link) {
            let (text, ink, fill, dot) = footer.link.badge();
            let hollow = if footer.link == TrayLink::Offline {
                1.0
            } else {
                0.0
            };
            let dot = rgb(dot);
            for id in [ids!(footer.signal), ids!(footer.badge_dot)] {
                self.view(id)
                    .apply_over(cx, live! { draw_bg: { color: (dot), hollow: (hollow) } });
            }
            let badge = self.view(ids!(footer.link_badge));
            badge.apply_over(cx, live! { draw_bg: { color: (fill) } });
            let label = self.label(ids!(footer.badge_text));
            let ink = rgb(ink);
            label.apply_over(cx, live! { draw_text: { color: (ink) } });
            style::set_label(cx, &label, text);
        }
        self.view(ids!(footer.link_badge)).set_visible(cx, !online);
        self.view(ids!(footer.meters)).set_visible(cx, online);
        self.view(ids!(footer.limit_box))
            .set_visible(cx, footer.limit.is_some());
        if let Some(limit) = &footer.limit {
            style::set_label(cx, &self.label(ids!(footer.limit_window)), &limit.window);
            style::set_label(
                cx,
                &self.label(ids!(footer.limit_percent)),
                &format!("{}%", limit.percent),
            );
            let share = limit.percent as f64 / 100.0;
            let tone = style::limit_tone(limit.percent);
            self.view(ids!(footer.limit_ring))
                .apply_over(cx, live! { draw_bg: { share: (share), tone: (tone) } });
        }
        self.view(ids!(footer.context_box))
            .set_visible(cx, footer.context.is_some());
        if let Some(percent) = footer.context {
            style::set_label(
                cx,
                &self.label(ids!(footer.context_percent)),
                &format!("{percent}%"),
            );
            let share = percent as f64 / 100.0;
            let tone = style::context_tone(percent);
            self.view(ids!(footer.context_pie))
                .apply_over(cx, live! { draw_bg: { share: (share), tone: (tone) } });
        }
        self.footer = Some(footer);
    }
}

/// A round trip the way Kettu writes one: whole milliseconds, and "<1 ms" below one.
pub fn latency_text(ms: u64) -> String {
    if ms == 0 {
        tr!("<1 ms", "<1 ms").to_owned()
    } else {
        trf!("{} ms", "{} ms", ms)
    }
}

/// The round trip after the computer's name in the footer.
fn latency_label(ms: u64) -> String {
    format!("· {}", latency_text(ms))
}

/// Columns of the computer's and the project's names that fit in a tray `width` units wide
/// beside the footer's other parts: the round trip, the badge or the meters.
fn name_columns(width: f64, footer: &TrayFooter) -> (usize, usize, bool) {
    let meta = column_width(META_PT);
    // The computer, the filler, and the badge or the meters, with the room between them.
    let mut taken = FOOTER_CHROME + HOST_MARK + 2.0 * FOOTER_SPACING;

    if footer.project.is_some() {
        taken += FOOTER_SPACING + PROJECT_MARK;
    }
    if footer.link == TrayLink::Online {
        if let Some(limit) = &footer.limit {
            let columns = columns_of(&limit.window) + 1 + percent_columns(limit.percent);
            taken += METER_MARK + columns as f64 * meta;
        }
        if let Some(percent) = footer.context {
            taken += METER_MARK + percent_columns(percent) as f64 * meta;
        }
        if footer.limit.is_some() && footer.context.is_some() {
            taken += 8.0;
        }
    } else {
        taken += BADGE_CHROME + columns_of(footer.link.badge().0) as f64 * column_width(BADGE_PT);
    }
    let host = columns_of(&footer.host).min(HOST_COLUMNS);
    let project = footer
        .project
        .as_deref()
        .map_or(0, |project| columns_of(project).min(PROJECT_COLUMNS));
    // Keep the host and project identifiable before spending space on latency.
    let latency = footer.shown_latency().is_some_and(|ms| {
        let cost = 5.0 + columns_of(&latency_label(ms)) as f64 * meta;
        if text::columns(width - taken - cost, META_PT) < host.min(4) + project.min(4) {
            return false;
        }
        taken += cost;
        true
    });
    let (host, project) = share_columns(text::columns(width - taken, META_PT), host, project);
    (host, project, latency)
}

/// Shares `room` columns between the computer's name, which asks for `host`, and the project's,
/// which asks for `project`. When both do not fit, each keeps half, or what it asks for if that
/// is less and the other takes the rest.
fn share_columns(room: usize, host: usize, project: usize) -> (usize, usize) {
    if host + project <= room {
        return (host, project);
    }
    let host_half = room.div_ceil(2);
    if host <= host_half {
        return (host, room - host);
    }
    let project_half = room - host_half;
    if project <= project_half {
        return (room - project, project);
    }
    (host_half, project_half)
}

/// Columns of "`percent`%".
fn percent_columns(percent: u32) -> usize {
    percent
        .checked_ilog10()
        .map_or(1, |digits| digits as usize + 1)
        + 1
}

impl ComposerTrayRef {
    /// See [`ComposerTray::set_footer`].
    pub fn set_footer(&self, cx: &mut Cx, footer: TrayFooter) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.set_footer(cx, footer);
        }
    }
}

/// The tightest of an agent's plan limits, like Kettu's ring: the window with the largest share
/// used. A window whose reset time has passed counts as unused, as the host has not reported
/// it since.
pub fn limit_meter(limits: &[RateLimit], now_ms: i64) -> Option<LimitMeter> {
    limits
        .iter()
        .filter(|limit| limit.used_percent.is_finite())
        .map(|limit| {
            let reset = limit.resets_at.is_some_and(|at| at <= now_ms);
            let used = if reset { 0.0 } else { limit.used_percent };
            (limit, used)
        })
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(limit, used)| LimitMeter {
            window: limit_window(&limit.label),
            percent: used.round().clamp(0.0, 100.0) as u32,
        })
}

/// A short name for a plan limit's window: "5h" for Claude's `five_hour` or Codex's
/// "codex (5h)", "7d" for weekly windows, else the label itself, shortened.
pub fn limit_window(label: &str) -> String {
    let lower = label.trim().to_ascii_lowercase();
    // Codex puts the window's length in brackets at the end.
    if let Some(name) = lower
        .rsplit_once('(')
        .and_then(|(_, rest)| rest.strip_suffix(')'))
        .and_then(duration_name)
    {
        return name;
    }
    if let Some(name) = duration_name(&lower) {
        return name;
    }
    let has = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    if has(&["five_hour", "five hour", "5-hour", "5 hour"]) {
        tr!("5小时", "5h").to_owned()
    } else if has(&["seven_day", "seven day", "weekly", "week", "7-day", "7 day"]) {
        tr!("7天", "7d").to_owned()
    } else if has(&["month"]) {
        tr!("30天", "30d").to_owned()
    } else {
        text::one_line(label, 10)
    }
}

/// "5h", "7d" or "300m" as Kettu names a window's length.
fn duration_name(text: &str) -> Option<String> {
    let text = text.trim();
    let unit = text.chars().last()?;
    let count: u32 = text[..text.len() - unit.len_utf8()].trim().parse().ok()?;
    Some(match unit {
        'h' => trf!("{count}小时", "{count}h"),
        'd' => trf!("{count}天", "{count}d"),
        'm' => trf!("{count}分钟", "{count}m"),
        _ => return None,
    })
}

/// The limits shown for a conversation, as the desktop picks them: the conversation's live
/// copy while the agent's own reading is the one in use, else the agent's stored reading or the
/// external feed. `true` for the live copy. The tray and the usage page both show these, so
/// they never disagree.
pub fn conversation_limits<'a>(
    usage: Option<&'a ThreadUsage>,
    agent: Option<&'a AgentInfo>,
) -> (&'a [RateLimit], bool) {
    let external = agent.is_some_and(|agent| agent.rate_limits_external);
    if let Some(usage) = usage
        && !external
        && !usage.rate_limits.is_empty()
    {
        return (&usage.rate_limits, true);
    }
    (agent.map_or(&[][..], |agent| &agent.rate_limits), false)
}

/// The tokens in the model's context and its size, as the desktop reads them: the last turn's
/// context, or its input, against the last turn's or the total's window.
pub fn context_tokens(usage: &ThreadUsage) -> Option<(u64, u64)> {
    let last = usage.last_turn.as_ref();
    let used = last.and_then(|turn| turn.context_used.or(turn.input))?;
    let window = last
        .and_then(|turn| turn.context_window)
        .or_else(|| usage.total.as_ref().and_then(|total| total.context_window))?;
    (used > 0 && window > 0).then_some((used, window))
}

/// How full the model's context is, in percent, when the agent reports it: the share of
/// [`context_tokens`], rounded as the usage page shows it.
pub fn context_percent(usage: &ThreadUsage) -> Option<u32> {
    let (used, window) = context_tokens(usage)?;
    Some(((used as f64 / window as f64).min(1.0) * 100.0).round() as u32)
}

#[cfg(test)]
mod tests {
    use arco_mobile_core::proto::TokenUsage;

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

    fn limit(label: &str, used: f64, resets_at: Option<i64>) -> RateLimit {
        RateLimit {
            label: label.into(),
            used_percent: used,
            resets_at,
            detail: None,
        }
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

    #[test]
    fn running_composer_reserves_both_actions_in_both_languages() {
        let measure = |_: Role, s: &str| columns_of(s) as f64 * 7.;
        for (mode, level) in [("完全访问", "高"), ("Full access", "High")] {
            let mut controls = Capsules {
                mode: Some((mode.into(), true)),
                model: Some(("GPT-6.3-Astra".into(), Some(level.into()))),
                plus: true,
                stop: true,
            };
            let running = fit_labels(366., &controls, measure);
            assert_eq!(running.model, "GPT-6.3-Astra");
            assert_eq!(running.effort, level);
            assert!(running.mode.is_empty());
            let narrow = fit_labels(296., &controls, measure);
            assert!(!narrow.model.is_empty());
            assert!(narrow.effort.is_empty());
            controls.stop = false;
            let wide = fit_labels(420., &controls, measure);
            assert_eq!(wide.mode, mode);
            assert_eq!(wide.effort, level);
            assert_eq!(wide.model, "GPT-6.3-Astra");
        }
    }

    #[test]
    fn host_labels_are_measured_as_the_same_single_line_we_display() {
        let controls = Capsules {
            mode: Some(("完全\n访问".into(), true)),
            model: Some(("A\r\nB".into(), Some("A\nB\tC\nD".into()))),
            ..Default::default()
        };
        let labels = fit_labels(380., &controls, |_, s| {
            assert!(!s.contains(['\n', '\r', '\t']));
            columns_of(s) as f64 * 7.
        });
        assert_eq!(labels.mode, "完全 访问");
        assert_eq!(labels.model, "A B");
        assert_eq!(labels.effort, "A B C D");
        assert!(control_label("  \n").is_none());
        assert!(control_label("A very long permission name").is_none());
    }

    #[test]
    fn compact_controls_show_a_complete_effort_or_just_the_model() {
        let controls = Capsules {
            mode: Some(("完全访问".into(), true)),
            model: Some(("GPT-6.3-Astra".into(), Some("中等".into()))),
            plus: true,
            stop: false,
        };
        let measure = |_: Role, text: &str| columns_of(text) as f64 * 6.5;
        let labels = fit_labels(356., &controls, measure);
        assert_eq!(labels.mode, "完全访问");
        assert_eq!(labels.model, "GPT-6.3-Astra");
        assert_eq!(labels.effort, "中等");
        // Rounded advances for the bundled bold model name and two Han glyphs.
        let labels = fit_labels(296., &controls, |role, _| match role {
            Role::Model => 90.,
            Role::Effort => 27.,
            Role::Mode => 54.,
        });
        assert!(labels.mode.is_empty());
        assert_eq!(labels.effort, "中等");
        assert_eq!(labels.model, "GPT-6.3-Astra");
    }

    #[test]
    fn a_wide_model_never_pushes_the_stop_button_offscreen() {
        let controls = Capsules {
            mode: Some(("Workspace write".into(), false)),
            model: Some(("W".repeat(500), Some("Medium".into()))),
            plus: true,
            stop: true,
        };
        let measure = |_: Role, s: &str| s.chars().count() as f64 * 13.;
        for width in [296., 334., 366., 386.] {
            let fit = fit_labels(width, &controls, measure);
            assert!(fit.model.ends_with('…'), "{fit:?}");
            assert!(fit.mode.is_empty());
            let effort = if fit.effort.is_empty() { 0. } else { 5. + measure(Role::Effort, &fit.effort) };
            assert!(measure(Role::Model, &fit.model) + effort + 214. <= width);
        }
    }

    #[test]
    fn the_tightest_limit_window_names_its_length() {
        let limits = [
            limit("five_hour", 23.4, None),
            limit("weekly", 61.0, Some(2_000)),
            limit("codex (7d)", 99.0, Some(500)),
        ];
        // At 1000 ms the Codex window has reset: the weekly one is the tightest.
        let meter = limit_meter(&limits, 1_000).unwrap();
        assert_eq!(meter.percent, 61);
        assert_eq!(meter.window, limit_window("weekly"));
        // Before that the Codex window wins.
        assert_eq!(limit_meter(&limits, 100).unwrap().percent, 99);
        assert_eq!(limit_meter(&[], 0), None);
        // A reading that is not a number is left out.
        assert_eq!(limit_meter(&[limit("x", f64::NAN, None)], 0), None);
        assert_eq!(
            limit_meter(&[limit("x", 140.0, None)], 0).unwrap().percent,
            100
        );
    }

    #[test]
    fn window_names_are_short() {
        // Tests speak the default language, Chinese.
        assert_eq!(limit_window("five_hour"), "5小时");
        assert_eq!(limit_window("codex (5h)"), "5小时");
        assert_eq!(limit_window("GPT-5 (7d)"), "7天");
        assert_eq!(limit_window("seven_day_opus"), "7天");
        assert_eq!(limit_window("Weekly"), "7天");
        assert_eq!(limit_window("codex (300m)"), "300分钟");
        assert_eq!(limit_window("credits"), "credits");
        let long = limit_window("a very long custom window");
        assert!(long.ends_with('…') && long.chars().count() <= 10, "{long}");
    }

    #[test]
    fn the_context_share_comes_from_the_last_turn() {
        let usage = |used: Option<u64>, window: Option<u64>| ThreadUsage {
            last_turn: Some(TokenUsage {
                context_used: used,
                context_window: window,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(
            context_percent(&usage(Some(42_000), Some(200_000))),
            Some(21)
        );
        assert_eq!(context_percent(&usage(Some(300), Some(200))), Some(100));
        assert_eq!(context_percent(&usage(Some(1), Some(0))), None);
        assert_eq!(context_percent(&usage(None, Some(200))), None);
        assert_eq!(context_percent(&ThreadUsage::default()), None);
        // Like the usage page: the input stands in for the context, the total's window for the
        // last turn's.
        let input_only = ThreadUsage {
            last_turn: Some(TokenUsage {
                input: Some(50),
                ..Default::default()
            }),
            total: Some(TokenUsage {
                context_window: Some(100),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(context_percent(&input_only), Some(50));
    }

    #[test]
    fn the_tray_names_each_connection_state() {
        assert_eq!(TrayLink::of(&Link::Ready), TrayLink::Online);
        assert_eq!(
            TrayLink::of(&Link::Connecting { attempt: 0 }),
            TrayLink::Connecting
        );
        assert_eq!(
            TrayLink::of(&Link::Connecting { attempt: 3 }),
            TrayLink::Reconnecting
        );
        assert_eq!(
            TrayLink::of(&Link::Offline { reason: "x".into() }),
            TrayLink::Offline
        );
        assert_eq!(TrayLink::of(&Link::Rejected), TrayLink::Refused);
    }

    #[test]
    fn the_footer_names_give_way_to_the_round_trip_and_the_meters() {
        let footer = TrayFooter {
            host: "workstation-at-home".into(),
            latency_ms: None,
            project: Some("arco-mobile-redesign".into()),
            link: TrayLink::Online,
            limit: None,
            context: None,
        };
        assert_eq!(
            name_columns(600.0, &footer),
            (HOST_COLUMNS, PROJECT_COLUMNS, false)
        );
        // A narrow phone with the slowest round trip and both meters full keeps a few columns.
        let busy = TrayFooter {
            latency_ms: Some(142),
            limit: Some(LimitMeter {
                window: "5h".into(),
                percent: 100,
            }),
            context: Some(100),
            ..footer.clone()
        };
        let (host, project, latency) = name_columns(320.0, &busy);
        assert!(host >= 4 && project >= 4 && !latency);
        assert!(name_columns(400.0, &busy).2);
        assert_eq!(latency_label(142), "· 142 ms");
        // The round trip shows only while the computer is online.
        let offline = TrayFooter {
            link: TrayLink::Offline,
            ..busy
        };
        assert_eq!(offline.shown_latency(), None);
        assert_eq!(share_columns(30, 12, 14), (12, 14));
        assert_eq!(share_columns(10, 3, 14), (3, 7));
        assert_eq!(share_columns(10, 12, 2), (8, 2));
        assert_eq!(share_columns(9, 12, 14), (5, 4));
        assert_eq!(share_columns(9, 12, 0), (9, 0));
        assert_eq!((percent_columns(0), percent_columns(100)), (2, 4));
    }
}
