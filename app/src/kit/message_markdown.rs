// Copyright the Moly Kit authors. Licensed under the Apache License, Version 2.0; see
// LICENSES/Apache-2.0.txt and NOTICE.
//
// Adapted from Moly Kit v0.2.4 `widgets/message_markdown.rs`. Changes for Arco: math rendering
// removed (no math widget dependency), Arco text colors, the copy icon path, and a variant for
// muted text such as reasoning. The type follows Kettu's phone conversation: headings a step
// above the text (`render::agent_markdown` folds deeper levels into `##`), even paragraph
// spacing, warm inline code and light code blocks with a slim copy bar.

use makepad_widgets::*;

live_design! {
    use link::theme::*;
    use link::widgets::*;
    use link::moly_kit_theme::*;
    use crate::style::*;

    use makepad_code_editor::code_view::CodeView;

    MD_LINE_SPACING = 1.45
    MD_FONT_COLOR = #x262626
    MD_CODE_INK = #A8431C

    pub MessageMarkdown = <Markdown> {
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
