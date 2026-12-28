// Copyright the Moly Kit authors. Licensed under the Apache License, Version 2.0; see
// LICENSES/Apache-2.0.txt and NOTICE.
//
// Adapted from Moly Kit v0.2.4 `widgets/message_markdown.rs`. Changes for Arco: math rendering
// removed (no math widget dependency), Arco text colors, the copy icon path, and a variant for
// muted text such as reasoning. The type follows Kettu's phone conversation: headings a step
// above the text (`render::agent_markdown` folds deeper levels into `##`), even paragraph
// spacing, warm inline code and light code blocks with a slim copy bar.

use makepad_widgets::*;
use pulldown_cmark::{CodeBlockKind, Event as Md, HeadingLevel, Options, Parser, Tag, TagEnd};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::arco_text::*;
    use link::widgets::*;
    use link::moly_kit_theme::*;
    use crate::style::*;

    use makepad_code_editor::code_view::CodeView;

    MD_LINE_SPACING = 1.43
    MD_FONT_COLOR = (ARCO_PROSE)
    MD_CODE_INK = (ARCO_INLINE)
    pub MessageCodeFont = <ARCO_FONT_CODE> { font_size: (9.0 * ARCO_CHAT_SCALE) }

    pub MessageMarkdown = {{ParsedMarkdown}} <Markdown> {
        padding: 0,
        margin: 0,
        paragraph_spacing: 10,
        pre_code_spacing: 12,
        heading_base_scale: 1.24
        inline_code_color: (MD_CODE_INK)

        font_color: (MD_FONT_COLOR),
        width: Fill, height: Fit,
        font_size: (12.0 * ARCO_CHAT_SCALE),
        // One card: what the code is with a copy button, and the code on the same ground.
        code_block = <SmoothView> {
            width: Fill,
            height: Fit,
            flow: Down
            margin: {top: 2, bottom: 4}
            padding: {bottom: 5}
            draw_bg: { color: (ARCO_CODE_BG), corner: 14.0 }
            <View> {
                width: Fill,
                height: Fit,
                align: { y: 0.5 }
                padding: {left: 14, right: 4, top: 2}
                language = <Label> {
                    width: Fill
                    padding: 0
                    draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_META) } }
                }
                copy_code_button = <PlainIconButton> {
                    width: 40, height: 36
                    icon_walk: { width: 18, height: 18 }
                    draw_icon: { svg_file: dep("crate://self/resources/icons/copy.svg") }
                }
            }
            code_view = <CodeView>{
                editor: {
                    margin: {top: 0, bottom: 0}
                    pad_left_top: vec2(14.0, 3.0)
                    width: Fill,
                    height: Fit,
                    draw_bg: { color: (ARCO_CODE_BG) },
                    draw_text: {
                        text_style: <MessageCodeFont> {}
                    }

                    // A light palette close to GitHub's, readable on the light block.
                    token_colors: {
                        whitespace: (ARCO_MUTED),
                        delimiter: (ARCO_TEXT2),
                        delimiter_highlight: (ARCO_TEXT),
                        error_decoration: (ARCO_DANGER),
                        warning_decoration: (ARCO_WARNING),

                        unknown: (ARCO_TEXT),
                        branch_keyword: (ARCO_KEYWORD),
                        constant: (ARCO_NUMBER),
                        identifier: (ARCO_TEXT),
                        loop_keyword: (ARCO_KEYWORD),
                        number: (ARCO_NUMBER),
                        other_keyword: (ARCO_KEYWORD),
                        punctuator: (ARCO_TEXT2),
                        string: (ARCO_STRING),
                        function: (ARCO_FUNCTION),
                        typename: (ARCO_TYPE),
                        comment: (ARCO_COMMENT),
                    }
                }
            }
        }
        use_code_block_widget: true

        list_item_layout: { padding: {left: 3.0, right: 0, top: 1.0, bottom: 4.0}, }
        list_item_walk: {margin: 0, height: Fit, width: Fill}
        code_layout: { padding: {top: 10.0, bottom: 10.0}}
        quote_layout: { padding: {left: 12, right: 10, top: 6.0, bottom: 6.0}}
        inline_code_padding: {left: 3, right: 3, top: 1, bottom: 1}

        link = {
            padding: { top: 1, bottom: 0 },
            draw_text: {
                color: (ARCO_PRIMARY_INK),
                color_pressed: (ARCO_PRIMARY_INK),
                color_hover: (ARCO_PRIMARY_INK),
            }
        }

        draw_normal: {
            color: (MD_FONT_COLOR),
            text_style: <ConversationBody> {}
        }
        draw_italic: {
            color: (MD_FONT_COLOR),
            text_style: {
                line_spacing: (MD_LINE_SPACING)
            }
        }
        draw_bold: {
            color: (MD_FONT_COLOR),
            text_style: <ConversationStrong> {}
        }
        draw_bold_italic: {
            color: (MD_FONT_COLOR),
            text_style: {
                line_spacing: (MD_LINE_SPACING)
            }
        }
        draw_fixed: {
            color: (MD_CODE_INK),
            text_style: <ARCO_FONT_CODE> {
                font_size: (11.25 * ARCO_CHAT_SCALE)
                line_spacing: (MD_LINE_SPACING)
            }
        }
        draw_block: {
            line_color: (MD_FONT_COLOR)
            sep_color: (ARCO_BORDER)
            quote_bg_color: (ARCO_SURFACE_MUTED)
            quote_fg_color: (ARCO_BORDER)
            code_color: (ARCO_INLINE_BG)
        }
    }

    // Reasoning and other secondary text.
    pub MutedMarkdown = <MessageMarkdown> {
        font_size: (10.5 * ARCO_CHAT_SCALE),
        font_color: (ARCO_MUTED),
        inline_code_color: (ARCO_INLINE)
        paragraph_spacing: 8,
        draw_normal: { color: (ARCO_MUTED) }
        draw_italic: { color: (ARCO_MUTED) }
        draw_bold: { color: (ARCO_TEXT2) }
        draw_bold_italic: { color: (ARCO_TEXT2) }
        draw_fixed: { color: (ARCO_INLINE) }
    }
}

// Makepad 1aa19396 reparses in draw_walk, even when only the row position
// changed. Keep owned events for the lifetime of the visible PortalList row.
#[derive(Live, LiveHook, Widget)]
pub struct ParsedMarkdown {
    #[deref]
    flow: Markdown,
    #[rust]
    source: String,
    #[rust]
    events: Vec<Md<'static>>,
    #[rust]
    markers: Vec<String>,
    #[live]
    paragraph_spacing: f64,
    #[live]
    pre_code_spacing: f64,
    #[live]
    heading_base_scale: f64,
    #[live]
    inline_code_color: Vec4f,
}

fn markdown_events(text: &str) -> Parser<'_> {
    Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_MATH)
}

/// The text of a message as it reads on screen, without the marks of its Markdown.
pub fn plain(text: &str) -> String {
    /// Ends what is there with `lines` line breaks, or as many as it has already.
    fn part(out: &mut String, lines: usize) {
        let end = out.trim_end().len();
        let gap = out[end..].matches('\n').count().max(lines);
        out.truncate(end);
        if end > 0 {
            out.extend(std::iter::repeat_n('\n', gap));
        }
    }
    let mut out = String::with_capacity(text.len());
    // The number of the next item of each list around the text, `None` for bullets.
    let mut lists: Vec<Option<u64>> = Vec::new();
    // Where the text of each link around the text begins, and where it leads.
    let mut links: Vec<(usize, String)> = Vec::new();
    // Between the marker of an item and its text nothing else begins a line.
    let mut item = false;
    let mut first_cell = true;
    for event in markdown_events(text) {
        match event {
            Md::Start(Tag::Paragraph | Tag::Heading { .. } | Tag::BlockQuote(_)) => {
                if !std::mem::take(&mut item) {
                    let lines = if lists.is_empty() { 2 } else { 1 };
                    part(&mut out, lines);
                }
            }
            Md::Start(Tag::CodeBlock(_)) => {
                item = false;
                part(&mut out, 2);
            }
            Md::End(TagEnd::CodeBlock) => part(&mut out, 2),
            Md::Start(Tag::List(first)) => {
                part(&mut out, if lists.is_empty() { 2 } else { 1 });
                lists.push(first);
            }
            Md::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Md::Start(Tag::Item) => {
                part(&mut out, 1);
                out.push_str(&"  ".repeat(lists.len().saturating_sub(1)));
                match lists.last_mut() {
                    Some(Some(number)) => {
                        out.push_str(&format!("{number}. "));
                        *number += 1;
                    }
                    _ => out.push_str("• "),
                }
                item = true;
            }
            Md::Start(Tag::Table(_)) => part(&mut out, 2),
            Md::Start(Tag::TableHead | Tag::TableRow) => {
                part(&mut out, 1);
                first_cell = true;
            }
            Md::Start(Tag::TableCell) => {
                if !std::mem::take(&mut first_cell) {
                    out.push_str(" | ");
                }
            }
            Md::Start(Tag::Link { dest_url, .. }) => {
                links.push((out.len(), dest_url.into_string()));
            }
            Md::End(TagEnd::Link) => {
                if let Some((from, url)) = links.pop()
                    && out.get(from..) != Some(url.as_str())
                {
                    out.push_str(&format!(" ({url})"));
                }
            }
            Md::Text(text) | Md::Code(text) | Md::InlineMath(text) | Md::DisplayMath(text) => {
                item = false;
                out.push_str(&text);
            }
            Md::Html(text) | Md::InlineHtml(text) => out.push_str(&text),
            // Chinese lines join without a space.
            Md::SoftBreak if out.ends_with(|last: char| !last.is_ascii()) => {}
            Md::SoftBreak => out.push(' '),
            Md::HardBreak => out.push('\n'),
            Md::Rule => {
                part(&mut out, 2);
                out.push_str("———");
            }
            _ => {}
        }
    }
    out.truncate(out.trim_end().len());
    out
}

/// The code editor receives only block text. Ignore prose, fence labels and inline code.
pub(super) fn visit_code_text(text: &str, mut visit: impl FnMut(&str)) {
    // Pulldown-cmark needs a fence or four columns of indentation to open a
    // code block, including inside lists and quotes. Tabs can supply that indent.
    if !text.contains("```")
        && !text.contains("~~~")
        && !text.contains("    ")
        && !text.contains('\t')
    {
        return;
    }
    let mut in_block = false;
    for event in markdown_events(text) {
        match event {
            Md::Start(Tag::CodeBlock(_)) => in_block = true,
            Md::End(TagEnd::CodeBlock) => in_block = false,
            Md::Text(text) if in_block => visit(&text),
            _ => {}
        }
    }
}

// Prepare marker strings and code once per source change. CodeView retains its
// own document, so every subsequent frame can borrow the same contiguous string.
fn parse(text: &str, markers: &mut Vec<String>) -> Vec<Md<'static>> {
    markers.clear();
    let mut lists = Vec::new();
    let mut parsed = Vec::new();
    let mut input = markdown_events(text);
    while let Some(event) = input.next() {
        match &event {
            Md::Start(Tag::List(start)) => lists.push(*start),
            Md::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Md::Start(Tag::Item) => {
                if let Some(Some(n)) = lists.last_mut() {
                    markers.push(format!("{n}. "));
                    *n += 1;
                } else {
                    // Empty is allocation-free and identifies an unordered item.
                    markers.push(String::new());
                }
            }
            Md::Start(Tag::CodeBlock(_)) => {
                let mut code = String::new();
                for part in input.by_ref() {
                    match part {
                        Md::Text(s) => code.push_str(&s),
                        Md::End(TagEnd::CodeBlock) => break,
                        _ => {}
                    }
                }
                parsed.push(event.into_static());
                parsed.push(Md::Text(code.into()));
                continue;
            }
            _ => {}
        }
        parsed.push(event.into_static());
    }
    parsed
}

impl Widget for ParsedMarkdown {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.flow.handle_event(cx, event, scope);
    }

    fn text(&self) -> String {
        self.source.clone()
    }

    fn set_text(&mut self, cx: &mut Cx, text: &str) {
        if self.source != text {
            // A replacement can change a link into code at the same child ID.
            self.flow.clear_items();
            text.clone_into(&mut self.source);
            self.events = parse(text, &mut self.markers);
            self.redraw(cx);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, _: &mut Scope, walk: Walk) -> DrawStep {
        let flow = &mut self.flow;
        flow.begin(cx, walk);
        let mut first = true;
        let mut markers = self.markers.iter();
        let mut marker_advance = None;
        let mut at_item_start = false;
        let mut events = self.events.iter();
        while let Some(event) = events.next() {
            let spacing = match event {
                Md::Start(Tag::Paragraph) if at_item_start => None,
                Md::Start(Tag::Paragraph | Tag::Heading { .. } | Tag::BlockQuote(_))
                | Md::DisplayMath(_)
                | Md::Rule => Some(self.paragraph_spacing),
                Md::Start(Tag::CodeBlock(_)) => Some(self.pre_code_spacing),
                Md::Start(Tag::Item) => Some(0.0),
                _ => None,
            };
            if let Some(gap) = spacing {
                if !first {
                    cx.turtle_new_line_with_spacing(gap);
                }
                first = false;
            }
            if !matches!(event, Md::Start(Tag::List(_))) {
                at_item_start = matches!(event, Md::Start(Tag::Item));
            }
            match event {
                Md::Start(Tag::Heading { level, .. }) => {
                    let scale = if *level == HeadingLevel::H1 {
                        1.0
                    } else {
                        0.91
                    };
                    flow.push_size_abs_scale(self.heading_base_scale * scale);
                    flow.bold.push();
                }
                Md::End(TagEnd::Heading(_)) => {
                    flow.bold.pop();
                    flow.font_sizes.pop();
                    cx.turtle_new_line();
                }
                Md::Start(Tag::Strong) => flow.bold.push(),
                Md::End(TagEnd::Strong) => flow.bold.pop(),
                Md::Start(Tag::Emphasis) => flow.italic.push(),
                Md::End(TagEnd::Emphasis) => flow.italic.pop(),
                Md::Start(Tag::BlockQuote(_)) => flow.begin_quote(cx),
                Md::End(TagEnd::BlockQuote(_)) => flow.end_quote(cx),
                Md::Start(Tag::List(_)) | Md::End(TagEnd::List(_)) => {}
                Md::Start(Tag::Item) => {
                    let mut label = markers
                        .next()
                        .map(String::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("• ");
                    let mut remaining = None;
                    if label == "• "
                        && let Some(Md::Text(body)) = events.clone().next()
                    {
                        if let Some(tail) = body.strip_prefix("✓ ") {
                            label = "✓ ";
                            remaining = Some(tail);
                            flow.font_colors
                                .push(crate::style::rgb(crate::style::GREEN_INK));
                        } else if let Some(tail) = body.strip_prefix("× ") {
                            label = "× ";
                            remaining = Some(tail);
                            flow.font_colors.push(crate::style::rgb(crate::style::RED));
                        }
                    }
                    let size = flow.font_sizes.last().copied().unwrap_or(flow.font_size);
                    let advance = match marker_advance {
                        Some((previous, points, advance)) if previous == label && points == size => {
                            advance
                        }
                        _ => {
                            flow.draw_normal.text_style.font_size = size;
                            let advance = flow
                                .draw_normal
                                .layout(cx, 0.0, 0.0, None, false, Align::default(), label)
                                .size_in_lpxs
                                .width;
                            marker_advance = Some((label, size, advance));
                            advance
                        }
                    };
                    let gutter = advance.max(20.0);
                    if remaining.is_none() {
                        flow.font_colors
                            .push(crate::style::rgb(crate::style::MUTED));
                    }
                    flow.begin_list_item(cx, label.trim_end(), f64::from(gutter / size.max(1.0)));
                    cx.turtle_mut().move_right_down(dvec2(f64::from(gutter - advance), 0.0));
                    if remaining.is_none() {
                        flow.font_colors.pop();
                    }
                    if let Some(tail) = remaining {
                        flow.font_colors.pop();
                        events.next();
                        if !tail.is_empty() {
                            flow.draw_text(cx, tail);
                        }
                    }
                }
                Md::End(TagEnd::Item) => flow.end_list_item(cx),
                Md::Start(Tag::CodeBlock(kind)) => {
                    let Some(Md::Text(code)) = events.next() else {
                        continue;
                    };
                    let block = flow.item_counted(cx, live_id!(code_block));
                    let language = match kind {
                        CodeBlockKind::Fenced(info) => info.split_ascii_whitespace().next(),
                        CodeBlockKind::Indented => None,
                    }
                    .filter(|name| name.len() <= 24)
                    .unwrap_or_else(|| arco_mobile_core::tr!("代码", "Code"));
                    crate::style::set_label(cx, &block.label(ids!(language)), language);
                    // The line break before the closing fence is not a line of the code.
                    block
                        .widget(ids!(code_view))
                        .set_text(cx, code.trim_end_matches('\n'));
                    block.draw_all_unscoped(cx);
                }
                Md::Start(Tag::Link { dest_url, .. }) => {
                    let link = flow.item_counted(cx, live_id!(link));
                    link.as_markdown_link().set_href(dest_url);
                    link.draw_all_unscoped(cx);
                }
                Md::Code(s) | Md::InlineMath(s) => {
                    flow.push_size_rel_scale(0.85);
                    flow.fixed.push();
                    flow.inline_code.push();
                    flow.font_colors.push(self.inline_code_color);
                    flow.draw_text(cx, s);
                    flow.font_colors.pop();
                    flow.inline_code.pop();
                    flow.fixed.pop();
                    flow.font_sizes.pop();
                }
                Md::DisplayMath(s) => {
                    flow.begin_code(cx);
                    flow.fixed.push();
                    flow.draw_text(cx, s);
                    flow.fixed.pop();
                    flow.end_code(cx);
                }
                Md::Rule => {
                    flow.sep(cx);
                    cx.turtle_new_line_with_spacing(self.paragraph_spacing);
                }
                Md::Text(s) => flow.draw_text(cx, s.trim_end_matches('\n')),
                Md::HardBreak => cx.turtle_new_line(),
                Md::SoftBreak => flow.draw_text(cx, " "),
                _ => {}
            }
        }
        flow.end(cx);
        DrawStep::done()
    }
}

#[cfg(test)]
#[test]
fn parsed_events_outlive_the_source_and_keep_code_and_links() {
    let events = parse(
        &format!("**{}** [link](https://example.org)\n\n```\nx\n```", "a"),
        &mut Vec::new(),
    );
    assert!(events.contains(&Md::Start(Tag::Strong)));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Md::Start(Tag::Link { .. })))
    );
    assert!(events.contains(&Md::Text("x\n".into())));
}

#[test]
fn nested_markers_and_code_are_prepared_only_on_source_change() {
    let mut markers = vec!["stale".into()];
    let events = parse(
        "3. one\n   - child\n4. two\n\n```rust\nlet n = 1;\n// 中文\n```",
        &mut markers,
    );
    assert_eq!(markers, ["3. ", "", "4. "]);
    assert!(events.contains(&Md::Text("let n = 1;\n// 中文\n".into())));
    let _ = parse("plain", &mut markers);
    assert!(markers.is_empty());
}

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn a_message_reads_without_its_marks() {
        let text = "# 结果\n\n标题按**可用宽度**截断，\n见 `style.rs` 和[说明](https://a.test/x)。\n\n1. 先量按钮\n2. 再给标题\n   - 至少 12 个字\n\n```rust\nlet **a** = 1;\n\nlet b = 2;\n```\n\n| 宽 | 字 |\n|---|---|\n| 360 | 12 |\n";
        assert_eq!(
            plain(text),
            "结果\n\n标题按可用宽度截断，见 style.rs 和说明 (https://a.test/x)。\n\n1. 先量按钮\n2. 再给标题\n  • 至少 12 个字\n\nlet **a** = 1;\n\nlet b = 2;\n\n宽 | 字\n360 | 12"
        );
    }

    #[test]
    fn plain_text_and_bare_links_stay_as_they_are() {
        assert_eq!(plain("Just text."), "Just text.");
        assert_eq!(plain("<https://a.test>"), "https://a.test");
        assert_eq!(plain("two\nlines"), "two lines");
        assert_eq!(plain("a * b * c"), "a * b * c");
        assert_eq!(plain(""), "");
    }
}
