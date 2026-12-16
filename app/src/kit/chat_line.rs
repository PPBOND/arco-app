// Copyright the Moly Kit authors. Licensed under the Apache License, Version 2.0; see
// apps/arco-mobile/LICENSES/Apache-2.0.txt and apps/arco-mobile/NOTICE.
//
// Adapted from Moly Kit v0.2.4 `widgets/chat_line.rs`. Changes for Arco: the line templates follow
// Arco timeline item kinds (user, agent, reasoning, tool call, plan, request, notice, turn end);
// approval lines carry the request's own options; the edit and delete menu is replaced by
// copy on long press; tool output and reasoning expand on tap.

use makepad_widgets::*;

live_design! {
    use link::theme::*;
    use link::widgets::*;
    use link::moly_kit_theme::*;
    use link::shaders::*;

    use crate::kit::message_markdown::*;
    use crate::kit::message_loading::*;

    Avatar = <RoundedView> {
        width: 24, height: 24
        align: {x: 0.5, y: 0.5}
        draw_bg: { color: #37567d, border_radius: 3.0 }
        letter = <Label> {
            padding: 0
            draw_text: {
                text_style: <THEME_FONT_BOLD> { font_size: 8.5 },
                color: #fff,
            }
            text: "A"
        }
    }

    Sender = <View> {
        width: Fill, height: Fit,
        spacing: 8,
        margin: {bottom: 6},
        align: {y: 0.5}
        avatar = <Avatar> {}
        name = <Label> {
            padding: 0
            draw_text: {
                text_style: <THEME_FONT_BOLD> { font_size: 10.5 },
                color: #101828
            }
        }
        meta = <Label> {
            padding: 0
            draw_text: {
                text_style: <THEME_FONT_REGULAR> { font_size: 9.0 },
                color: #667085
            }
        }
    }

    pub ChatLine = {{ChatLine}} <View> {
        flow: Down,
        width: Fill, height: Fit,
        padding: {left: 12, right: 12, top: 8, bottom: 8},
        message_section = <View> {
            flow: Down,
            width: Fill, height: Fit,
            sender = <Sender> {}
            content_section = <View> {
                width: Fill, height: Fit,
                flow: Down, spacing: 4,
                margin: { left: 32 }
                markdown = <MessageMarkdown> {}
            }
        }
    }

    pub UserLine = <ChatLine> {
        message_section = {
            sender = { avatar = { draw_bg: { color: #008F7E } letter = { text: "Y" } } name = { text: "You" } }
            content_section = {
                files = <Label> {
                    padding: 0
                    width: Fill
                    draw_text: { wrap: Word, text_style: <THEME_FONT_REGULAR> { font_size: 9.0 }, color: #667085 }
                }
            }
        }
    }

    pub AgentLine = <ChatLine> {
        message_section = {
            sender = { avatar = { draw_bg: { color: #3451D1 } } }
        }
    }

    // A header that toggles its body. Used for reasoning and tool calls.
    Toggle = <View> {
        width: Fill, height: Fit,
        cursor: Hand
        padding: {top: 6, bottom: 6, left: 10, right: 10}
        spacing: 8
        align: {y: 0.5}
        show_bg: true
        draw_bg: { color: #F2F4F7 }
        summary = <Label> {
            width: Fill
            padding: 0
            draw_text: { wrap: Ellipsis, text_style: <THEME_FONT_REGULAR> { font_size: 9.5 }, color: #344054 }
        }
        chevron = <Label> {
            padding: 0
            draw_text: { text_style: <THEME_FONT_REGULAR> { font_size: 9.5 }, color: #667085 }
            text: "Show"
        }
    }

    pub ReasoningLine = {{ChatLine}} <View> {
        width: Fill, height: Fit,
        flow: Down,
        padding: {left: 44, right: 12, top: 4, bottom: 4},
        toggle = <Toggle> {}
        body = <View> {
            visible: false
            width: Fill, height: Fit,
            padding: {left: 10, right: 10, top: 6, bottom: 6}
            text = <MutedMarkdown> {}
        }
    }

    pub ToolLine = {{ChatLine}} <View> {
        width: Fill, height: Fit,
        flow: Down,
        padding: {left: 44, right: 12, top: 4, bottom: 4},
        toggle = <Toggle> {}
        body = <RoundedView> {
            visible: false
            width: Fill, height: Fit,
            padding: 10
            draw_bg: { color: #1d2330, border_radius: 0.0 }
            text = <Label> {
                width: Fill
                padding: 0
                draw_text: {
                    wrap: Word
                    text_style: <THEME_FONT_CODE> { font_size: 9.0 }
                    color: #c5cee0
                }
            }
        }
    }

    pub PlanLine = <View> {
        width: Fill, height: Fit,
        flow: Down,
        padding: {left: 44, right: 12, top: 4, bottom: 4},
        text = <MutedMarkdown> {}
    }

    ApprovalButton = <Button> {
        height: 36
        padding: {left: 14, right: 14, top: 0, bottom: 0},
        draw_text: {
            text_style: <THEME_FONT_BOLD> { font_size: 10 },
            color: #fff
            color_hover: #fff
            color_down: #fff
            color_focus: #fff
            color_disabled: #fff
        }
        draw_bg: {
            instance enabled: 1.0
            uniform base: #3451D1
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, 6.0);
                sdf.fill(mix(#98A2B3, mix(self.base, self.base * 0.85, self.down), self.enabled));
                return sdf.result;
            }
        }
    }

    RejectButton = <ApprovalButton> {
        draw_bg: { base: #B42318 }
    }

    // A permission request or questions the agent is waiting on.
    pub RequestLine = <ChatLine> {
        message_section = {
            padding: {left: 12, right: 12, top: 12, bottom: 12}
            show_bg: true
            draw_bg: { color: #fff3e0 }
            sender = {
                avatar = { draw_bg: { color: #ff9800 } letter = { text: "!" } }
                name = { text: "Waiting for you" }
            }
            content_section = {
                margin: {left: 0}
                spacing: 8
                title = <Label> {
                    width: Fill
                    padding: 0
                    draw_text: { wrap: Word, text_style: <THEME_FONT_BOLD> { font_size: 10.5 }, color: #101828 }
                }
                detail = <RoundedView> {
                    width: Fill, height: Fit,
                    padding: 8
                    draw_bg: { color: #ffffffcc, border_radius: 4.0 }
                    text = <Label> {
                        width: Fill
                        padding: 0
                        draw_text: { wrap: Word, text_style: <THEME_FONT_CODE> { font_size: 9.0 }, color: #344054 }
                    }
                }
                actions = <View> {
                    width: Fill, height: Fit,
                    flow: RightWrap, spacing: 6,
                    opt0 = <ApprovalButton> {}
                    opt1 = <ApprovalButton> {}
                    opt2 = <ApprovalButton> {}
                    opt3 = <ApprovalButton> {}
                    answer = <ApprovalButton> { text: "Answer" }
                    dismiss = <RejectButton> { text: "Dismiss" }
                }
                status = <Label> {
                    width: Fill
                    padding: 0
                    draw_text: { wrap: Word, text_style: <THEME_FONT_REGULAR> { font_size: 9.5 }, color: #667085 }
                }
            }
        }
    }

    pub NoticeLine = <View> {
        width: Fill, height: Fit,
        padding: {left: 44, right: 12, top: 4, bottom: 4},
        text = <Label> {
            width: Fill
            padding: 0
            draw_text: { wrap: Word, text_style: <THEME_FONT_REGULAR> { font_size: 9.5 }, color: #93370D }
        }
    }

    pub TurnLine = <View> {
        width: Fill, height: Fit,
        padding: {left: 44, right: 12, top: 2, bottom: 10},
        text = <Label> {
            padding: 0
            draw_text: { text_style: <THEME_FONT_REGULAR> { font_size: 8.5 }, color: #98A2B3 }
        }
    }

    pub LoadingLine = <View> {
        width: Fill, height: Fit,
        padding: {left: 44, right: 12, top: 8, bottom: 8},
        loading = <MessageLoading> {}
    }

    pub OlderLine = <View> {
        width: Fill, height: Fit,
        padding: 12
        align: {x: 0.5}
        text = <Label> {
            padding: 0
            draw_text: { text_style: <THEME_FONT_REGULAR> { font_size: 9.0 }, color: #667085 }
            text: "Loading earlier messages…"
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
