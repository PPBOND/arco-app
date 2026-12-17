// Copyright the Moly Kit authors. Licensed under the Apache License, Version 2.0; see
// LICENSES/Apache-2.0.txt and NOTICE.
//
// Adapted from Moly Kit v0.2.4 `widgets/message_markdown.rs`. Changes for Arco: math rendering
// removed (no math widget dependency), Arco text colors, the copy icon path, and a variant for
// muted text such as reasoning. The type follows Kettu's phone conversation: headings a step
// above the text (`render::agent_markdown` folds deeper levels into `##`), even paragraph
// spacing, warm inline code and light code blocks with a slim copy bar.

use makepad_widgets::*;
use pulldown_cmark::{Event as Md, HeadingLevel, Options, Parser, Tag, TagEnd};

live_design! {
    use link::theme::*;
    use link::widgets::*;
    use link::moly_kit_theme::*;
    use crate::style::*;

    use makepad_code_editor::code_view::CodeView;

    MD_LINE_SPACING = 1.45
    MD_FONT_COLOR = #x262626
    MD_CODE_INK = #A8431C

    pub MessageMarkdown = {{ParsedMarkdown}} <Markdown> {
        padding: 0,
        margin: 0,
        paragraph_spacing: 11,
        pre_code_spacing: 10,
        // H1 is 1.5 times the text and H2 1.125 times; `##` is the deepest level the agent's
        // text keeps.
        heading_base_scale: 1.5

        font_color: (MD_FONT_COLOR),
        width: Fill, height: Fit,
        font_size: 12.0,
        code_block = <View> {
            width: Fill,
            height: Fit,
            flow: Down
            margin: {top: 2, bottom: 4}
            <RoundedView> {
                width: Fill,
                height: Fit,
                align: { x: 1.0, y: 0.5 }
                padding: {left: 10, right: 2, top: 2, bottom: 0}
                draw_bg: {
                    color: #EDEDEF
                    border_radius: 0.0
                }
                copy_code_button = <ButtonFlat> {
                    text: ""
                    margin: {right: 2}
                    draw_bg: {
                        border_size: 0.0
                    }
                    icon_walk: {
                        width: 12, height: Fit,
                        margin: { left: 10 }
                    }
                    draw_icon: {
                        color: #x6E6E6E
                        color_hover: #x1F1F1F
                        color_down: #x1F1F1F
                        color_focus: #x6E6E6E
                        svg_file: dep("crate://self/resources/kit/copy.svg"),
                    }
                }
            }
            code_view = <CodeView>{
                editor: {
                    margin: {top: 0, bottom: 0}
                    pad_left_top: vec2(10.0, 9.0)
                    width: Fill,
                    height: Fit,
                    draw_bg: { color: #F5F5F7 },
                    draw_text: {
                        text_style: <ARCO_FONT_CODE> {
                            font_size: 9,
                        }
                    }

                    // A light palette close to GitHub's, readable on the light block.
                    token_colors: {
                        whitespace: #x6E6E6E,
                        delimiter: #x5C5C5C,
                        delimiter_highlight: #x1F1F1F,
                        error_decoration: #DC3F3A,
                        warning_decoration: #x936600,

                        unknown: #x24292F,
                        branch_keyword: #CF222E,
                        constant: #0550AE,
                        identifier: #x24292F,
                        loop_keyword: #CF222E,
                        number: #0550AE,
                        other_keyword: #CF222E,
                        punctuator: #x5C5C5C,
                        string: #x0A3069,
                        function: #x8250DF,
                        typename: #x953800,
                        comment: #x6E7781,
                    }
                }
            }
        }
        use_code_block_widget: true

        list_item_layout: { padding: {left: 6.0, right: 6, top: 4.0, bottom: 0}, }
        list_item_walk: {margin: 0, height: Fit, width: Fill}
        code_layout: { padding: {top: 10.0, bottom: 10.0}}
        quote_layout: { padding: {left: 12, right: 10, top: 6.0, bottom: 6.0}}
        inline_code_padding: {left: 3, right: 3, top: 1, bottom: 1}

        link = {
            padding: { top: 1, bottom: 0 },
            draw_text: {
                color: #x0A59CC,
                color_pressed: #x0A4FB8,
                color_hover: #x0A4FB8,
            }
        }

        draw_normal: {
            color: (MD_FONT_COLOR),
            text_style: {
                line_spacing: (MD_LINE_SPACING)
            }
        }
        draw_italic: {
            color: (MD_FONT_COLOR),
            text_style: {
                line_spacing: (MD_LINE_SPACING)
            }
        }
        draw_bold: {
            color: (MD_FONT_COLOR),
            text_style: {
                line_spacing: (MD_LINE_SPACING)
            }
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
                font_size: 12.0
                line_spacing: (MD_LINE_SPACING)
            }
        }
        draw_block: {
            line_color: (MD_FONT_COLOR)
            sep_color: (#E6E6E6)
            quote_bg_color: (#F5F5F7)
            quote_fg_color: (#D0D0D4)
            code_color: (#FDEEE8)
        }
    }

    // Reasoning and other secondary text.
    pub MutedMarkdown = <MessageMarkdown> {
        font_size: 10.0,
        font_color: #x6E6E6E,
        paragraph_spacing: 8,
        draw_normal: { color: #x6E6E6E }
        draw_italic: { color: #x6E6E6E }
        draw_bold: { color: #x5C5C5C }
        draw_bold_italic: { color: #x5C5C5C }
        draw_fixed: { color: #8A5A3C }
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
    #[live]
    paragraph_spacing: f64,
    #[live]
    pre_code_spacing: f64,
    #[live]
    heading_base_scale: f64,
}

fn parse(text: &str) -> Vec<Md<'static>> {
    Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_MATH)
        .map(Md::into_static)
        .collect()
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
            self.events = parse(text);
            self.redraw(cx);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, _: &mut Scope, walk: Walk) -> DrawStep {
        let flow = &mut self.flow;
        flow.begin(cx, walk);
        let mut first = true;
        let mut lists = Vec::new();
        let mut events = self.events.iter();
        while let Some(event) = events.next() {
            let spacing = match event {
                Md::Start(Tag::Paragraph | Tag::Heading { .. } | Tag::BlockQuote(_))
                | Md::DisplayMath(_) | Md::Rule => Some(self.paragraph_spacing),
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
            match event {
                Md::Start(Tag::Heading { level, .. }) => {
                    let scale = if *level == HeadingLevel::H1 { 1.0 } else { 0.75 };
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
                Md::Start(Tag::List(start)) => lists.push(*start),
                Md::End(TagEnd::List(_)) => { lists.pop(); }
                Md::Start(Tag::Item) => {
                    if let Some(Some(n)) = lists.last_mut() {
                        flow.begin_list_item(cx, &format!("{n}."), 2.5);
                        *n += 1;
                    } else {
                        flow.begin_list_item(cx, "•", 2.5);
                    }
                }
                Md::End(TagEnd::Item) => flow.end_list_item(cx),
                Md::Start(Tag::CodeBlock(_)) => {
                    let mut code = String::new();
                    for part in events.by_ref() {
                        match part {
                            Md::Text(s) => code.push_str(s),
                            Md::End(TagEnd::CodeBlock) => break,
                            _ => {}
                        }
                    }
                    let block = flow.item_counted(cx, live_id!(code_block));
                    block.widget(ids!(code_view)).set_text(cx, &code);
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
                    flow.draw_text(cx, s);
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
    let events = parse(&format!("**{}** [link](https://example.org)\n\n```\nx\n```", "a"));
    assert!(events.contains(&Md::Start(Tag::Strong)));
    assert!(events.iter().any(|e| matches!(e, Md::Start(Tag::Link { .. }))));
    assert!(events.contains(&Md::Text("x\n".into())));
}
