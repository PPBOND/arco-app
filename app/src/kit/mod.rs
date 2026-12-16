// Copyright the Moly Kit authors. Licensed under the Apache License, Version 2.0; see
// apps/arco-mobile/LICENSES/Apache-2.0.txt and apps/arco-mobile/NOTICE.
//
// Adapted from Moly Kit v0.2.4 (https://github.com/moly-ai/moly-ai, commit 33b09e82) for Arco.
// The widgets render Arco timeline items and report user intent to the app. They never contact
// a model, run a tool or read an attachment themselves.

//! Chat widgets derived from Moly Kit: Markdown messages with code blocks, the message list and
//! the prompt input.

use makepad_widgets::*;

pub mod chat_line;
pub mod message_loading;
pub mod message_markdown;
pub mod messages;
pub mod prompt_input;
pub mod theme;

pub fn live_design(cx: &mut Cx) {
    theme::live_design(cx);
    // Moly Kit widgets read their theme through this link.
    cx.link(live_id!(moly_kit_theme), live_id!(theme_moly_kit_light));
    makepad_code_editor::live_design(cx);
    message_markdown::live_design(cx);
    message_loading::live_design(cx);
    chat_line::live_design(cx);
    messages::live_design(cx);
    prompt_input::live_design(cx);
}
