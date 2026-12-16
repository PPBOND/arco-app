// Copyright the Moly Kit authors. Licensed under the Apache License, Version 2.0; see
// apps/arco-mobile/LICENSES/Apache-2.0.txt and apps/arco-mobile/NOTICE.
//
// Adapted from Moly Kit v0.2.4 `widgets/chat_line.rs`. Changes for Arco: the line templates follow
// Arco timeline item kinds (user, agent, reasoning, tool call, plan, request, notice, turn end)
// and are restyled after Kettu's phone conversation (user bubbles, plain agent text, one-line
// tool rows, request cards); approval lines carry the request's own options; the edit and delete
// menu is replaced by copy on long press; tool output and reasoning expand on tap.

use makepad_widgets::*;

live_design! {
    use link::theme::*;
    use link::widgets::*;
    use link::moly_kit_theme::*;
    use link::shaders::*;

    use crate::kit::message_markdown::*;
    use crate::kit::message_loading::*;
    use crate::style::*;

    // Kettu's conversation: the user's words in a bubble on the right, the agent's answer as
    // plain text, tool steps and thinking as quiet one-line rows, and requests as cards.
    pub ChatLine = {{ChatLine}} <View> {
        flow: Down,
        width: Fill, height: Fit,
        padding: {left: 16, right: 16, top: 6, bottom: 6},
        message_section = <View> {
            flow: Down,
            width: Fill, height: Fit,
            content_section = <View> {
                width: Fill, height: Fit,
                flow: Down, spacing: 4,
                markdown = <MessageMarkdown> {}
            }
            meta_box = <View> {
                visible: false
                width: Fill, height: Fit
                padding: {top: 4}
                meta = <SmallText> {}
            }
        }
    }

    pub UserLine = {{ChatLine}} <View> {
        width: Fill, height: Fit,
        flow: Down, spacing: 4
        padding: {left: 56, right: 16, top: 8, bottom: 8},
        align: {x: 1.0}
        bubble = <RoundedView> {
            width: Fit, height: Fit,
            padding: {left: 14, right: 14, top: 10, bottom: 10}
            draw_bg: { color: #EDECE7, border_radius: 8.0 }
            markdown = <Label> {
                width: Fit
                padding: 0
                draw_text: {
                    wrap: Word
                    color: (ARCO_TEXT)
                    text_style: <THEME_FONT_REGULAR> { font_size: 11.0, line_spacing: 1.4 }
                }
            }
        }
        files_box = <View> {
            visible: false
            width: Fit, height: Fit
            files = <SmallText> { draw_text: { color: (ARCO_MUTED) } }
        }
    }

    pub AgentLine = <ChatLine> {}

    // A header that toggles its body. Used for reasoning and tool calls.
    Toggle = <View> {
        width: Fill, height: Fit,
        cursor: Hand
        padding: {top: 5, bottom: 5}
        spacing: 6
        align: {y: 0.5}
        <Icon> {
            icon_walk: { width: 12, height: 12 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/next.svg"), color: (ARCO_FAINT) }
        }
        summary = <Label> {
            width: Fill
            padding: 0
            draw_text: { wrap: Ellipsis, text_style: <THEME_FONT_REGULAR> { font_size: 9.5 }, color: (ARCO_MUTED) }
        }
        chevron = <Label> {
            padding: 0
            draw_text: { text_style: <THEME_FONT_REGULAR> { font_size: 9.0 }, color: (ARCO_FAINT) }
        }
    }

    pub ReasoningLine = {{ChatLine}} <View> {
        width: Fill, height: Fit,
        flow: Down,
        padding: {left: 16, right: 16, top: 2, bottom: 2},
        toggle = <Toggle> {}
        body = <View> {
            visible: false
            width: Fill, height: Fit,
            padding: {left: 18, right: 4, top: 2, bottom: 6}
            text = <MutedMarkdown> {}
        }
    }

    pub ToolLine = {{ChatLine}} <View> {
        width: Fill, height: Fit,
        flow: Down,
        padding: {left: 16, right: 16, top: 2, bottom: 2},
        toggle = <Toggle> {}
        body = <RoundedView> {
            visible: false
            width: Fill, height: Fit,
            margin: {top: 4, bottom: 6}
            padding: 12
            draw_bg: { color: #x1E2128, border_radius: 6.0 }
            text = <Label> {
                width: Fill
                padding: 0
                draw_text: {
                    wrap: Word
                    text_style: <THEME_FONT_CODE> { font_size: 9.0 }
                    color: #D5DBE6
                }
            }
        }
    }

    pub PlanLine = <View> {
        width: Fill, height: Fit,
        flow: Down,
        padding: {left: 16, right: 16, top: 4, bottom: 4},
        <RoundedView> {
            width: Fill, height: Fit
            padding: 12
            draw_bg: { color: (ARCO_SURFACE), border_radius: 6.0, border_size: 1.0, border_color: (ARCO_BORDER) }
            text = <MutedMarkdown> {}
        }
    }

    // A full-width answer button. `base`, `line` and the text color come from the request.
    ApprovalButton = <Button> {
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
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(1.0, 1.0, self.rect_size.x - 2.0, self.rect_size.y - 2.0, 6.0);
                let fill = mix(self.base, self.base * 0.94, self.down);
                sdf.fill_keep(mix(#EFEEEA, fill, self.enabled));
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
        draw_bg: { base: #FFFFFF, line: #E3E1DA }
    }

    // A permission request or questions the agent is waiting on, as a card.
    pub RequestLine = {{ChatLine}} <View> {
        width: Fill, height: Fit,
        flow: Down,
        padding: {left: 14, right: 14, top: 8, bottom: 8},
        card = <RoundedView> {
            width: Fill, height: Fit,
            flow: Down, spacing: 10
            padding: 16
            draw_bg: { color: (ARCO_SURFACE), border_radius: 9.0, border_size: 1.0, border_color: #F1D9C8 }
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
                draw_text: { wrap: Word, text_style: <THEME_FONT_BOLD> { font_size: 11.0, line_spacing: 1.35 }, color: (ARCO_TEXT) }
            }
            detail = <RoundedView> {
                width: Fill, height: Fit,
                padding: 10
                draw_bg: { color: (ARCO_BG), border_radius: 5.0 }
                text = <Label> {
                    width: Fill
                    padding: 0
                    draw_text: { wrap: Word, text_style: <THEME_FONT_CODE> { font_size: 9.0 }, color: #x45433E }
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
                    draw_text: { wrap: Word, text_style: <THEME_FONT_REGULAR> { font_size: 9.5 }, color: (ARCO_MUTED) }
                }
            }
        }
    }

    pub NoticeLine = <View> {
        width: Fill, height: Fit,
        padding: {left: 16, right: 16, top: 4, bottom: 4},
        text = <Label> {
            width: Fill
            padding: 0
            draw_text: { wrap: Word, text_style: <THEME_FONT_REGULAR> { font_size: 9.5 }, color: (ARCO_WARNING) }
        }
    }

    pub TurnLine = <View> {
        width: Fill, height: Fit,
        padding: {left: 16, right: 16, top: 2, bottom: 12},
        spacing: 6
        align: {y: 0.5}
        <Icon> {
            icon_walk: { width: 12, height: 12 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/check.svg"), color: (ARCO_SUCCESS) }
        }
        text = <Label> {
            padding: 0
            draw_text: { text_style: <THEME_FONT_REGULAR> { font_size: 8.5 }, color: (ARCO_FAINT) }
        }
    }

    pub LoadingLine = <View> {
        width: Fill, height: Fit,
        padding: {left: 16, right: 16, top: 8, bottom: 8},
        loading = <MessageLoading> {}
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
    /// Long press or secondary click: copy the line's text.
    Copy,
    /// The collapsible header was tapped.
    Toggle,
    /// One of the request's own options, by position.
    Option(usize),
    Answer,
    Dismiss,
    None,
}

/// One rendered line. All line templates share it, so their buttons and gestures report the
/// same actions.
#[derive(Live, Widget, LiveHook)]
pub struct ChatLine {
    #[deref]
    deref: View,
}

impl Widget for ChatLine {
    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        self.deref.draw_walk(cx, scope, walk)
    }

    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.deref.handle_event(cx, event, scope);
        let uid = self.widget_uid();
        if let Event::Actions(actions) = event {
            if self
                .view(ids!(toggle))
                .finger_up(actions)
                .is_some_and(|up| up.was_tap())
            {
                cx.widget_action(uid, &scope.path, ChatLineAction::Toggle);
            }
            for (index, id) in [ids!(opt0), ids!(opt1), ids!(opt2), ids!(opt3)]
                .iter()
                .enumerate()
            {
                if self.button(*id).clicked(actions) {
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
            Hit::FingerLongPress(_) => cx.widget_action(uid, &scope.path, ChatLineAction::Copy),
            Hit::FingerUp(up)
                if up.was_tap()
                    && up.is_mouse()
                    && up
                        .mouse_button()
                        .is_some_and(|button| button.is_secondary()) =>
            {
                cx.widget_action(uid, &scope.path, ChatLineAction::Copy)
            }
            _ => {}
        }
    }
}
