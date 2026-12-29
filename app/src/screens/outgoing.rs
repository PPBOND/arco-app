//! The message sent last, until the host has it. It has left the composer, which is free for the
//! next one. This card over the composer tells what becomes of it, and once the phone cannot
//! settle it alone, what the user can do: send it again, put it back, or drop it.

use arco_mobile_core::{
    session::{Attempt, Delivery},
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    state::SentAction,
    style::{set_button, set_label},
    text,
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::screens::chat_actions::FloatingCard;

    pub OutgoingCard = {{OutgoingCard}} {
        width: Fill, height: Fit
        calm: (ARCO_RAISED_CARD)
        asking: (ARCO_WARNING_BG)
        card = <FloatingCard> {
            visible: false
            margin: {left: 4, right: 4}
            spacing: 10
            padding: {left: 18, right: 18, top: 13, bottom: 15}
            <View> {
                width: Fill, height: Fit
                flow: Right, spacing: 10
                align: {y: 0.5}
                clock_box = <View> {
                    width: Fit, height: Fit
                    clock = <Symbol> {
                        icon_walk: { width: 20, height: 20 }
                        draw_icon: { svg_file: dep("crate://self/resources/icons/clock.svg"), color: (ARCO_MUTED) }
                    }
                }
                alert_box = <View> {
                    visible: false
                    width: Fit, height: Fit
                    <Symbol> {
                        icon_walk: { width: 20, height: 20 }
                        draw_icon: { svg_file: dep("crate://self/resources/icons/alert.svg"), color: (ARCO_WARNING) }
                    }
                }
                <View> {
                    width: Fill, height: Fit
                    flow: Down, spacing: 2
                    subject = <LineText> { draw_text: { text_style: { font_size: (ARCO_SIZE_SUB) } } }
                    state = <MutedText> { width: Fill }
                }
            }
            choices = <View> {
                visible: false
                width: Fill, height: Fit
                flow: RightWrap, spacing: 8
                again = <MiniButton> { height: 36 }
                back = <MiniButton> { height: 36 }
                forget = <MiniButton> { height: 36 }
            }
        }
    }
}

/// Most messages are confirmed at once. The card comes for one that takes longer, or it would
/// flash by with every message.
const AT_ONCE_SECONDS: f64 = 0.6;

#[derive(Live, LiveHook, Widget)]
pub struct OutgoingCard {
    #[deref]
    view: View,
    /// The card's color while the phone works on it, and once it needs the user.
    #[live]
    calm: Vec4,
    #[live]
    asking: Vec4,
    /// The `clientMessageId` of the message on its way, and whether it takes long.
    #[rust]
    sending: Option<(String, bool)>,
    #[rust]
    timer: Timer,
}

impl Widget for OutgoingCard {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        if self.timer.is_event(event).is_some()
            && let Some((_, long)) = self.sending.as_mut()
        {
            *long = true;
            self.view(ids!(card)).set_visible(cx, true);
            self.redraw(cx);
        }
        self.view.handle_event(cx, event, scope);
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        self.view.draw_walk(cx, scope, walk)
    }
}

/// The message in one line: its pictures, which a long text would push out, then its text.
fn subject(sent: &Attempt) -> String {
    let text = text::flat(&sent.text);
    let pictures = match sent.images.len() {
        0 => None,
        1 => Some(tr!("1 张图片", "1 picture").to_owned()),
        count => Some(trf!("{count} 张图片", "{count} pictures")),
    };
    pictures
        .into_iter()
        .chain((!text.is_empty()).then_some(text))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// What becomes of it. `starts`: it begins a conversation.
fn state(sent: &Attempt, starts: bool) -> &'static str {
    match (sent.delivery, starts) {
        (Delivery::Sending, _) if !sent.images.is_empty() => {
            tr!("正在上传，等待电脑确认…", "Uploading, waiting for the computer…")
        }
        (Delivery::Sending, _) => {
            tr!("正在发送，等待电脑确认…", "Sending, waiting for the computer…")
        }
        (Delivery::Unconfirmed | Delivery::Checking, false) => tr!(
            "正在确认电脑是否收到，不会重复发送。",
            "Checking whether the computer got it. It will not be sent twice."
        ),
        (Delivery::Unconfirmed | Delivery::Checking, true) => tr!(
            "正在确认电脑是否已开始这个会话，不会重复开始。",
            "Checking whether the computer started this conversation. It will not start twice."
        ),
        (Delivery::Unknown, false) => tr!(
            "电脑无法确认是否收到。先看看会话里有没有这条消息，再决定怎么处理。",
            "The computer cannot tell whether it got this message. Look for it in the conversation first."
        ),
        (Delivery::Unknown, true) => tr!(
            "电脑无法确认这个会话是否已开始。先看看会话列表里有没有它，再决定怎么处理。",
            "The computer cannot tell whether this conversation started. Look for it in the list first."
        ),
        (Delivery::NotSent, _) => tr!(
            "没有发送出去。内容还在这里，可以再发一次或放回输入框。",
            "Not sent. It is kept here: send it again or put it back to edit it."
        ),
    }
}

impl OutgoingCardRef {
    /// Shows what becomes of `sent`, or nothing once it is settled.
    pub fn show(&self, cx: &mut Cx, sent: Option<&Attempt>, starts: bool) {
        let Some(mut inner) = self.borrow_mut() else {
            return;
        };
        let card = inner.view.view(ids!(card));
        let Some(sent) = sent else {
            inner.sending = None;
            card.set_visible(cx, false);
            return;
        };
        let known = inner.sending.as_ref().filter(|(id, _)| *id == sent.client_message_id);
        let long = known.is_some_and(|(_, long)| *long);
        if known.is_none() {
            inner.sending = Some((sent.client_message_id.clone(), false));
            cx.stop_timer(inner.timer);
            inner.timer = cx.start_timeout(AT_ONCE_SECONDS);
        }
        card.set_visible(cx, long || sent.delivery != Delivery::Sending);
        let asks = !sent.is_under_way();
        let color = if asks { inner.asking } else { inner.calm };
        card.apply_over(cx, live! { draw_bg: { color: (color) } });
        card.view(ids!(clock_box)).set_visible(cx, !asks);
        card.view(ids!(alert_box)).set_visible(cx, asks);
        card.view(ids!(choices)).set_visible(cx, asks);
        set_label(cx, &card.label(ids!(subject)), &subject(sent));
        set_label(cx, &card.label(ids!(state)), state(sent, starts));
        set_button(cx, &card.button(ids!(again)), tr!("重新发送", "Send again"));
        set_button(cx, &card.button(ids!(back)), tr!("放回输入框", "Edit"));
        set_button(cx, &card.button(ids!(forget)), tr!("移除", "Remove"));
    }

    /// What the user chose to do with it.
    pub fn chosen(&self, actions: &Actions) -> Option<SentAction> {
        let inner = self.borrow()?;
        [
            (ids!(again), SentAction::Again),
            (ids!(back), SentAction::TakeBack),
            (ids!(forget), SentAction::Forget),
        ]
        .into_iter()
        .find(|(id, _)| inner.view.button(*id).clicked(actions))
        .map(|(_, action)| action)
    }
}

#[cfg(test)]
mod tests {
    use arco_mobile_core::session::{DraftImage, Target};

    use super::*;

    #[test]
    fn a_message_is_named_by_its_pictures_and_its_text() {
        let sent = |text: &str, pictures: usize| Attempt {
            client_message_id: "m1".into(),
            text: text.into(),
            files: Vec::new(),
            inserted: Vec::new(),
            images: (0..pictures)
                .map(|index| DraftImage {
                    mime_type: "image/jpeg".into(),
                    id: index.to_string(),
                    data: "QQ==".into(),
                })
                .collect(),
            target: Target::Send {
                thread_id: "t".into(),
            },
            delivery: Delivery::Sending,
        };
        assert_eq!(subject(&sent("看看\n 这个 ", 0)), "看看 这个");
        assert_eq!(subject(&sent("", 1)), "1 张图片");
        assert_eq!(subject(&sent("看看这个", 3)), "3 张图片 · 看看这个");
        assert_eq!(state(&sent("", 1), false), "正在上传，等待电脑确认…");
    }
}
