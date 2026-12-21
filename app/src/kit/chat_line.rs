// Copyright the Moly Kit authors. Licensed under the Apache License, Version 2.0; see
// LICENSES/Apache-2.0.txt and NOTICE.
//
// Adapted from Moly Kit v0.2.4 `widgets/chat_line.rs`. Changes for Arco: the line templates follow
// Arco timeline item kinds and are restyled after Kettu's phone conversation: the user's words in
// a soft bubble with their pictures, the agent's answer as plain text with its pictures, runs of
// reasoning and tool steps folded into one work line that expands into step lines, plans and
// requests as cards; approval lines carry the request's own options; the edit and delete menu is
// replaced by the line's own menu on long press (copy and Arco's conversation operations); steps
// expand on tap and pictures open on tap.

use makepad_widgets::*;

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::widgets::*;
    use link::moly_kit_theme::*;
    use link::shaders::*;

    use crate::kit::message_markdown::*;
    use crate::style::*;

    // A picture in a message. Its size follows the picture; a tap opens it full screen, where
    // every picture of the message can be paged through. The last slot says how many more there
    // are.
    ThumbSlot = <View> {
        visible: false
        width: Fit, height: Fit
        flow: Overlay
        cursor: Hand
        image = <RoundImage> { width: 120, height: 120, draw_bg: { radius: 5.0 } }
        more = <RoundedView> {
            visible: false
            width: Fill, height: Fill
            align: {x: 0.5, y: 0.5}
            draw_bg: { color: #0000008C, border_radius: 5.0 }
            count = <Label> {
                padding: 0
                draw_text: { color: #FFFFFF, text_style: <THEME_FONT_BOLD> { font_size: 12.0 } }
            }
        }
    }

    // The user's text in the bubble: on its own a rounded bubble; a long message is several of
    // these, square where they meet (see `fill_user_part`).
    pub UserBubbleFont = <ConversationBody> {}

    UserBubble = <View> {
        width: Fit, height: Fit
        bubble = <View> {
            width: Fit, height: Fit,
            padding: {left: 13, right: 13, top: 9, bottom: 9}
            show_bg: true
            draw_bg: {
                color: (ARCO_BUBBLE)
                uniform radius: 9.0
                // 1.0 where this part of a long message meets the part above or below.
                instance joined_top: 0.0
                instance joined_bottom: 0.0
                fn pixel(self) -> vec4 {
                    // A joined edge reaches past the quad by more than the corner: its rounding
                    // and antialiasing fall outside, so the parts meet with no seam.
                    let reach = 3.0 * self.radius;
                    let top = -reach * self.joined_top;
                    let bottom = self.rect_size.y + reach * self.joined_bottom;
                    let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                    sdf.box(0.0, top, self.rect_size.x, bottom - top, self.radius);
                    sdf.fill(self.color);
                    return sdf.result;
                }
            }
            markdown = <Label> {
                width: Fit
                padding: 0
                draw_text: {
                    color: (ARCO_TEXT)
                    text_style: <UserBubbleFont> {}
                }
            }
        }
    }

    PictureStatus = <View> {
        visible: false
        width: Fill, height: Fit
        picture_label = <MutedText> {width: Fill}
    }

    pub ChatLine = {{ChatLine}} <View> {
        flow: Down,
        width: Fill, height: Fit,
        padding: {left: 16, right: 16, top: 6, bottom: 6},
        markdown = <MessageMarkdown> {}
    }

    // The user's words on the right in a soft bubble, their pictures above it.
    pub UserLine = {{ChatLine}} <View> {
        width: Fill, height: Fit,
        flow: Down, spacing: 6
        padding: {left: 54, right: 18, top: 10, bottom: 7},
        align: {x: 1.0}
        images = <View> {
            visible: false
            width: Fit, height: Fit
            flow: RightWrap, spacing: 6
            img0 = <ThumbSlot> {}
            img1 = <ThumbSlot> {}
            img2 = <ThumbSlot> {}
            img3 = <ThumbSlot> {}
        }
        picture_status = <PictureStatus> {}
        bubble_box = <UserBubble> {}
        files_box = <View> {
            visible: false
            width: Fit, height: Fit
            spacing: 4
            align: {y: 0.5}
            <Icon> {
                icon_walk: { width: 11, height: 11 }
                draw_icon: { svg_file: dep("crate://self/resources/icons/attach.svg"), color: (ARCO_FAINT) }
            }
            files = <SmallText> { draw_text: { color: (ARCO_MUTED) } }
        }
    }

    // A later part of a long user message: more of the same bubble, and the files under the
    // last part.
    pub UserPart = {{ChatLine}} <View> {
        width: Fill, height: Fit,
        flow: Down, spacing: 6
        padding: {left: 54, right: 18, top: 0, bottom: 0},
        align: {x: 1.0}
        bubble_box = <UserBubble> {}
        files_box = <View> {
            visible: false
            width: Fit, height: Fit
            spacing: 4
            align: {y: 0.5}
            <Icon> {
                icon_walk: { width: 11, height: 11 }
                draw_icon: { svg_file: dep("crate://self/resources/icons/attach.svg"), color: (ARCO_FAINT) }
            }
            files = <SmallText> { draw_text: { color: (ARCO_MUTED) } }
        }
    }

    ProjectPicture = <View> {
        visible: false
        width: Fill, height: Fit
        flow: Down
        linked = <ThumbSlot> {}
        hint = <View> {
            width: Fill, height: Fit
            text = <SmallText> { draw_text: { color: (ARCO_MUTED) } }
        }
    }

    // Every part of a reply uses the same Markdown widget and full available width.
    pub AgentLine = {{ChatLine}} <View> {
        width: Fill, height: Fit,
        flow: Down, spacing: 8
        padding: {left: 18, right: 18, top: 9, bottom: 7},
        markdown_box = <View> {
            width: Fill, height: Fit
            markdown = <MessageMarkdown> {}
        }
        project_picture = <ProjectPicture> {}
        images = <View> {
            visible: false
            width: Fill, height: Fit
            flow: RightWrap, spacing: 6
            img0 = <ThumbSlot> {}
            img1 = <ThumbSlot> {}
            img2 = <ThumbSlot> {}
            img3 = <ThumbSlot> {}
        }
        picture_status = <PictureStatus> {}
        meta_box = <View> {
            visible: false
            width: Fill, height: Fit
            meta = <SmallText> {}
        }
    }

    StepBadge = <RoundedView> {
        width: 23, height: 23
        align: {x: 0.5, y: 0.5}
        draw_bg: { color: (ARCO_SURFACE_MUTED), border_radius: 3.0 }
        icon = <Icon> {
            icon_walk: { width: 12, height: 12, margin: 0 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/tool.svg"), color: (ARCO_MUTED) }
        }
    }

    Chevron = <Icon> {
        icon_walk: { width: 9, height: 9 }
        draw_icon: { svg_file: dep("crate://self/resources/icons/next.svg"), color: (ARCO_FAINT) }
    }

    // Several reasoning and tool steps in a row, folded into what they did.
    pub WorkLine = {{ChatLine}} <View> {
        width: Fill, height: Fit,
        padding: {left: 14, right: 18, top: 3, bottom: 3},
        toggle = <View> {
            width: Fill, height: 32
            cursor: Hand
            spacing: 9
            align: {y: 0.5}
            padding: {left: 4, right: 4}
            chevron = <Chevron> {}
            badge = <StepBadge> {}
            summary = <Label> {
                width: Fill
                padding: 0
                flow: Right, draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: 10.0 } }
            }
            live = <Dot> { visible: false, width: 7, height: 7, draw_bg: { color: (ARCO_PRIMARY) } }
        }
    }

    // One step: what it is, its state, and on tap its output.
    pub StepLine = {{ChatLine}} <View> {
        width: Fill, height: Fit,
        flow: Down,
        padding: {left: 14, right: 18, top: 2, bottom: 2},
        toggle = <View> {
            width: Fill, height: 32
            cursor: Hand
            spacing: 9
            align: {y: 0.5}
            padding: {left: 4, right: 4}
            badge = <StepBadge> {}
            title = <Label> {
                width: Fill
                padding: 0
                flow: Right, draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: 10.0 } }
            }
            state_box = <View> {
                visible: false
                width: Fit, height: Fit
                state = <Label> {
                    padding: 0
                    draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: 9.0 } }
                }
            }
            chevron = <Chevron> {}
        }
        body = <View> {
            visible: false
            width: Fill, height: Fit,
            flow: Down, spacing: 6
            padding: {left: 26, right: 0, top: 2, bottom: 8}
            code = <RoundedView> {
                width: Fill, height: Fit
                padding: {left: 11, right: 11, top: 9, bottom: 9}
                draw_bg: { color: (ARCO_CODE_BG), border_radius: 5.0 }
                text = <Label> {
                    width: Fill
                    padding: 0
                    draw_text: {
                        color: (ARCO_TEXT2)
                        text_style: <ARCO_FONT_CODE> { font_size: 8.5, line_spacing: 1.35 }
                    }
                }
            }
            thought = <View> {
                width: Fill, height: Fit
                text = <MutedMarkdown> {}
            }
            project_picture = <ProjectPicture> {}
            picture_status = <PictureStatus> {}
            images = <View> {
                visible: false
                width: Fill, height: Fit
                flow: RightWrap, spacing: 6
                img0 = <ThumbSlot> {}
                img1 = <ThumbSlot> {}
            }
        }
    }

    // A later part of an expanded step's output, under the part before.
    pub StepPart = {{ChatLine}} <View> {
        width: Fill, height: Fit,
        flow: Down,
        padding: {left: 38, right: 18, top: 0, bottom: 8},
        code = <RoundedView> {
            width: Fill, height: Fit
            padding: {left: 11, right: 11, top: 9, bottom: 9}
            draw_bg: { color: (ARCO_CODE_BG), border_radius: 5.0 }
            text = <Label> {
                width: Fill
                padding: 0
                draw_text: {
                    color: (ARCO_TEXT2)
                    text_style: <ARCO_FONT_CODE> { font_size: 8.5, line_spacing: 1.35 }
                }
            }
        }
        thought = <View> {
            width: Fill, height: Fit
            text = <MutedMarkdown> {}
        }
        picture_status = <PictureStatus> {}
        images = <View> {
            visible: false
            width: Fill, height: Fit
            flow: RightWrap, spacing: 6
            img0 = <ThumbSlot> {}
            img1 = <ThumbSlot> {}
        }
    }

    pub PlanLine = <View> {
        width: Fill, height: Fit,
        flow: Down,
        padding: {left: 14, right: 14, top: 6, bottom: 6},
        <RoundedView> {
            width: Fill, height: Fit
            flow: Down, spacing: 8
            padding: {left: 13, right: 13, top: 11, bottom: 12}
            draw_bg: { color: (ARCO_SURFACE), border_radius: 7.0, border_size: 1.0, border_color: (ARCO_BORDER) }
            <View> {
                width: Fill, height: Fit
                spacing: 8
                align: {y: 0.5}
                title = <Label> {
                    padding: 0
                    draw_text: { color: (ARCO_TEXT), text_style: <THEME_FONT_BOLD> { font_size: 9.5 } }
                }
                progress = <SmallText> {}
            }
            text = <Label> {
                width: Fill
                padding: 0
                draw_text: {
                    color: (ARCO_TEXT2)
                    text_style: <THEME_FONT_REGULAR> { font_size: 10.0, line_spacing: 1.6 }
                }
            }
        }
    }

    // A full-width answer button. `base`, `line` and the text color come from the request.
    ApprovalButton = <Button> {
        enable_long_press: true
        width: Fill, height: 44
        padding: {left: 14, right: 14, top: 0, bottom: 0},
        draw_text: {
            text_style: <THEME_FONT_BOLD> { font_size: 10.5 },
            color: (ARCO_PRIMARY)
            color_hover: (ARCO_PRIMARY)
            color_down: (ARCO_PRIMARY)
            color_focus: (ARCO_PRIMARY)
            color_disabled: (ARCO_FAINT)
        }
        draw_bg: {
            instance enabled: 1.0
            uniform base: (ARCO_PRIMARY_SOFT)
            uniform line: #00000000
            uniform theme_surface_muted: (ARCO_SURFACE_MUTED)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(1.0, 1.0, self.rect_size.x - 2.0, self.rect_size.y - 2.0, 6.0);
                let fill = mix(self.base, self.base * 0.94, self.down);
                sdf.fill_keep(mix(self.theme_surface_muted, fill, self.enabled));
                sdf.stroke(self.line, 1.0);
                return sdf.result;
            }
        }
    }

    RejectButton = <ApprovalButton> {
        draw_text: {
            color: (ARCO_DANGER)
            color_hover: (ARCO_DANGER)
            color_down: (ARCO_DANGER)
            color_focus: (ARCO_DANGER)
        }
        draw_bg: { base: (ARCO_SURFACE), line: (ARCO_BORDER) }
    }

    // A permission request or questions the agent is waiting on, as a card.
    pub RequestLine = {{ChatLine}} <View> {
        width: Fill, height: Fit,
        flow: Down,
        padding: {left: 14, right: 14, top: 8, bottom: 8},
        card = <RoundedView> {
            width: Fill, height: Fit,
            flow: Down, spacing: 10
            padding: 15
            draw_bg: { color: (ARCO_SURFACE), border_radius: 9.0, border_size: 1.0, border_color: (ARCO_ATT_RING) }
            <View> {
                width: Fill, height: Fit
                spacing: 7
                align: {y: 0.5}
                badge = <Dot> { draw_bg: { color: (ARCO_ACCENT) } }
                name = <Label> {
                    padding: 0
                    draw_text: { text_style: <THEME_FONT_BOLD> { font_size: 9.5 }, color: (ARCO_ACCENT) }
                }
            }
            title = <Label> {
                width: Fill
                padding: 0
                draw_text: { text_style: <THEME_FONT_BOLD> { font_size: 11.0, line_spacing: 1.4 }, color: (ARCO_TEXT) }
            }
            detail = <RoundedView> {
                width: Fill, height: Fit,
                padding: 10
                draw_bg: { color: (ARCO_CODE_BG), border_radius: 5.0 }
                text = <Label> {
                    width: Fill
                    padding: 0
                    draw_text: { text_style: <ARCO_FONT_CODE> { font_size: 8.5, line_spacing: 1.35 }, color: (ARCO_TEXT2) }
                }
            }
            actions = <View> {
                width: Fill, height: Fit,
                flow: Down, spacing: 8,
                opt0 = <ApprovalButton> {}
                opt1 = <ApprovalButton> {}
                opt2 = <ApprovalButton> {}
                opt3 = <ApprovalButton> {}
                answer = <ApprovalButton> {}
                dismiss = <RejectButton> {}
            }
            status_box = <View> {
                visible: false
                width: Fill, height: Fit
                status = <Label> {
                    width: Fill
                    padding: 0
                    draw_text: { text_style: <THEME_FONT_REGULAR> { font_size: 9.5 }, color: (ARCO_MUTED) }
                }
            }
        }
    }

    pub NoticeLine = <View> {
        width: Fill, height: Fit,
        padding: {left: 14, right: 14, top: 4, bottom: 4},
        box = <RoundedView> {
            width: Fill, height: Fit
            padding: {left: 11, right: 11, top: 8, bottom: 8}
            draw_bg: { color: (ARCO_SURFACE_MUTED), border_radius: 5.0 }
            text = <Label> {
                width: Fill
                padding: 0
                draw_text: { text_style: <THEME_FONT_REGULAR> { font_size: 9.5, line_spacing: 1.4 }, color: (ARCO_TEXT2) }
            }
        }
    }

    pub TurnLine = <View> {
        width: Fill, height: Fit,
        padding: {left: 16, right: 16, top: 2, bottom: 16},
        spacing: 6
        align: {y: 0.5}
        icon = <Icon> {
            icon_walk: { width: 11, height: 11 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/check.svg"), color: (ARCO_SUCCESS) }
        }
        text = <Label> {
            padding: 0
            draw_text: { text_style: <THEME_FONT_REGULAR> { font_size: 8.5 }, color: (ARCO_FAINT) }
        }
    }

    // A running turn has no measurable completion percentage. This row
    // needs no timer or per-frame redraw while the agent is quiet.
    pub WorkingLine = <View> {
        width: Fill, height: 36
        padding: {left: 16, right: 16}
        align: {y: 0.5}
        spacing: 7
        <Icon> {
            icon_walk: {width: 14, height: 14}
            draw_icon: {svg_file: dep("crate://self/resources/icons/spark.svg"), color: (ARCO_PRIMARY)}
        }
        status = <Label> {
            padding: 0
            draw_text: {color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> {font_size: 10.5}}
        }
    }

    pub OlderLine = <View> {
        width: Fill, height: Fit,
        padding: 12
        align: {x: 0.5}
        text = <Label> {
            padding: 0
            draw_text: { text_style: <THEME_FONT_REGULAR> { font_size: 9.0 }, color: (ARCO_MUTED) }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, DefaultNone)]
pub enum ChatLineAction {
    /// Long press or secondary click: the line's menu, with copy and what its item offers.
    Menu,
    /// The collapsible header was tapped.
    Toggle,
    /// One of the request's own options, by position.
    Option(usize),
    Answer,
    Dismiss,
    /// A picture of the line, by position.
    Image(usize),
    ProjectPicture,
    None,
}

/// One rendered line. All line templates share it, so their buttons and gestures report the
/// same actions.
#[derive(Live, Widget, LiveHook)]
pub struct ChatLine {
    #[deref]
    deref: View,
}

const IMAGE_SLOTS: [&[LiveId]; 4] = [ids!(img0), ids!(img1), ids!(img2), ids!(img3)];
const OPTION_SLOTS: [&[LiveId]; 4] = [ids!(opt0), ids!(opt1), ids!(opt2), ids!(opt3)];

impl Widget for ChatLine {
    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        self.deref.draw_walk(cx, scope, walk)
    }

    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.deref.handle_event(cx, event, scope);
        let uid = self.widget_uid();
        if let Event::Actions(actions) = event {
            let tapped = |view: ViewRef| view.finger_up(actions).is_some_and(|up| up.was_tap());
            if tapped(self.view(ids!(project_picture.linked))) {
                cx.widget_action(uid, &scope.path, ChatLineAction::ProjectPicture);
            }
            if tapped(self.view(ids!(toggle))) {
                cx.widget_action(uid, &scope.path, ChatLineAction::Toggle);
            }
            for (index, id) in IMAGE_SLOTS.iter().enumerate() {
                if tapped(self.view(id)) {
                    cx.widget_action(uid, &scope.path, ChatLineAction::Image(index));
                }
            }
            for (index, id) in OPTION_SLOTS.iter().enumerate() {
                if self.button(id).clicked(actions) {
                    cx.widget_action(uid, &scope.path, ChatLineAction::Option(index));
                }
            }
            if self.button(ids!(answer)).clicked(actions) {
                cx.widget_action(uid, &scope.path, ChatLineAction::Answer);
            }
            if self.button(ids!(dismiss)).clicked(actions) {
                cx.widget_action(uid, &scope.path, ChatLineAction::Dismiss);
            }
        }
        match event.hits(cx, self.area()) {
            Hit::FingerLongPress(_) => cx.widget_action(uid, &scope.path, ChatLineAction::Menu),
            Hit::FingerUp(up)
                if up.was_tap()
                    && up.is_mouse()
                    && up
                        .mouse_button()
                        .is_some_and(|button| button.is_secondary()) =>
            {
                cx.widget_action(uid, &scope.path, ChatLineAction::Menu)
            }
            _ => {}
        }
    }
}
