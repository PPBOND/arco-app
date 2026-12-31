//! Closed Mermaid fences in chat replies. The image worker lays out and rasterizes them offline.

use std::{ops::Range, sync::Arc};

use makepad_widgets::image_cache::ImageBuffer;
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};
use resvg::{tiny_skia, usvg};

const MAX_SOURCE: usize = 16 * 1024;
const MAX_LINES: usize = 512;
const MAX_PIXELS: f32 = 1_500_000.0;
const MAX_SIDE: f32 = 2048.0;

pub struct Fence {
    pub span: Range<usize>,
    pub source: String,
    /// A complete standalone code fence for the fallback renderer.
    pub code: String,
}

pub fn fences(text: &str) -> Vec<Fence> {
    if !text.contains("```") && !text.contains("~~~") {
        return Vec::new();
    }
    let mut events = Parser::new(text).into_offset_iter();
    let mut diagrams = Vec::new();
    while let Some((event, span)) = events.next() {
        let Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) = event else {
            continue;
        };
        if !info
            .split_ascii_whitespace()
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case("mermaid"))
            || span.len() > MAX_SOURCE + 256
        {
            continue;
        }
        let mut source = String::new();
        let mut body_end = 0;
        for (part, range) in events.by_ref() {
            match part {
                Event::Text(line) => {
                    source.push_str(&line);
                    body_end = range.end;
                }
                Event::End(TagEnd::CodeBlock) => break,
                _ => {}
            }
        }
        let raw = text[span.clone()].trim();
        let Some(marker) = raw.chars().next().filter(|ch| matches!(ch, '`' | '~')) else {
            continue;
        };
        let opening = raw.chars().take_while(|ch| *ch == marker).count();
        let closing = raw
            .lines()
            .last()
            .unwrap_or_default()
            .trim()
            .trim_start_matches(['>', ' ', '\t']);
        if body_end >= span.end
            || closing.len() < opening
            || !closing.chars().all(|ch| ch == marker)
            || source.len() > MAX_SOURCE
            || source.trim().is_empty()
            || source.lines().count() > MAX_LINES
        {
            continue;
        }
        let delimiter = marker.to_string().repeat(opening);
        let code = format!("{delimiter}mermaid\n{source}{delimiter}");
        diagrams.push(Fence { span, source, code });
    }
    diagrams
}

/// Use the same Roboto and Han faces as the chat text.
pub struct Fonts {
    family: String,
    database: Arc<usvg::fontdb::Database>,
}

impl Fonts {
    pub fn from_bytes(han: Vec<u8>, latin: Vec<u8>) -> Option<Self> {
        let mut database = usvg::fontdb::Database::new();
        database.load_font_data(han);
        let han = database.faces().next()?.families.first()?.0.clone();
        database.load_font_data(latin);
        let family = format!("Roboto, {han}, sans-serif");
        database.set_sans_serif_family("Roboto");
        Some(Self {
            family,
            database: Arc::new(database),
        })
    }
}

#[derive(Clone, Copy)]
pub struct Style {
    pub dark: bool,
    pub width: usize,
    pub dpi: f32,
}

pub fn render(source: &str, style: Style, fonts: &Fonts) -> Option<ImageBuffer> {
    let mut theme = if style.dark {
        mermaid_svg::Theme::dark()
    } else {
        mermaid_svg::Theme::default_theme()
    }
    .with_font(fonts.family.clone())
    .with_font_size(13.0);
    let (paper, ink, muted, surface, outline, accent, accent_line, edge) = if style.dark {
        (
            "#000000", "#E8E9EB", "#A0A2AB", "#1C1D23", "#393B45", "#1B2840", "#5273A4", "#858D9C",
        )
    } else {
        (
            "#FFFFFF", "#22242A", "#646872", "#F6F7F9", "#D5DAE3", "#EEF5FF", "#A3BCE0", "#727E91",
        )
    };
    theme.bg = paper.into();
    theme.fg = ink.into();
    theme.fg_muted = muted.into();
    theme.flow_node_fill = accent.into();
    theme.flow_node_stroke = accent_line.into();
    theme.flow_edge_stroke = edge.into();
    theme.flow_label_bg = paper.into();
    theme.flow_cluster_fill = surface.into();
    theme.flow_cluster_stroke = outline.into();
    theme.actor_fill = accent.into();
    theme.actor_stroke = accent_line.into();
    theme.arrow_stroke = edge.into();
    theme.lifeline = outline.into();
    theme.responsive = false;
    let svg = mermaid_svg::render_with(source, &theme).ok()?;
    if svg.len() > 2 * 1024 * 1024 {
        return None;
    }
    let options = usvg::Options {
        fontdb: fonts.database.clone(),
        // Chat text cannot load images from the filesystem or the network.
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(&svg, &options).ok()?;
    // The engine adds a canvas margin. Frame the actual drawing with a small,
    // consistent inset, including strokes and markers, before fitting it to the row.
    let bounds = tree.root().abs_stroke_bounding_box();
    let left = (bounds.left() - 8.0).max(0.0);
    let top = (bounds.top() - 8.0).max(0.0);
    let width = (bounds.right() + 8.0).min(tree.size().width()) - left;
    let height = (bounds.bottom() + 8.0).min(tree.size().height()) - top;
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let fit = style
        .dpi
        .min(style.width as f32 / width)
        .min((MAX_PIXELS / (width * height)).sqrt())
        .min(MAX_SIDE / width)
        .min(MAX_SIDE / height);
    let (w, h) = (
        (width * fit).floor().max(1.) as u32,
        (height * fit).floor().max(1.) as u32,
    );
    let mut pixels = tiny_skia::Pixmap::new(w, h)?;
    let (sx, sy) = (w as f32 / width, h as f32 / height);
    let transform = tiny_skia::Transform::from_row(sx, 0.0, 0.0, sy, -left * sx, -top * sy);
    resvg::render(&tree, transform, &mut pixels.as_mut());
    let data = pixels
        .pixels()
        .iter()
        .map(|pixel| {
            let rgba = pixel.demultiply();
            u32::from_be_bytes([rgba.alpha(), rgba.red(), rgba.green(), rgba.blue()])
        })
        .collect();
    Some(ImageBuffer {
        width: w as usize,
        height: h as usize,
        data,
        animation: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_complete_mermaid_fences_are_extracted() {
        let markdown = "Before\n\n```MERMAID\nflowchart TD\n  A --> B\n```\n\nAfter";
        let mut blocks = fences(markdown);
        assert_eq!(blocks.len(), 1);
        let diagram = blocks.pop().unwrap();
        assert_eq!(diagram.source, "flowchart TD\n  A --> B\n");
        assert!(markdown[diagram.span].starts_with("```MERMAID"));
        assert_eq!(diagram.code, "```mermaid\nflowchart TD\n  A --> B\n```");

        assert!(fences("```mermaid\nflowchart TD\nA --> B\n").is_empty());
        assert!(fences("```mermaid\nflowchart TD\nA --> B\n    ```").is_empty());
        assert!(fences("~~~txt\n```mermaid\nflowchart TD\nA --> B\n```\n~~~").is_empty());
    }

    #[test]
    fn rasterizes_chinese_flowchart_and_sequence_within_phone_bounds() {
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../fonts/ArcoSansSC-Regular.ttf"
        ))
        .unwrap();
        let fonts = Fonts::from_bytes(
            bytes,
            include_bytes!("../resources/fonts/RobotoChat-Regular.ttf").to_vec(),
        )
        .unwrap();
        let style = Style {
            dark: true,
            width: 340,
            dpi: 2.5,
        };
        for source in [
            "flowchart TD\nA[开始] --> B[完成]",
            "sequenceDiagram\nparticipant A as 手机\nparticipant B as 电脑\nA->>B: 上传图片",
        ] {
            let image = render(source, style, &fonts).unwrap();
            assert!((1..=340).contains(&image.width));
            assert_eq!(image.data.len(), image.width * image.height);
            let first = image.data[0];
            assert!(image.data.iter().any(|pixel| *pixel != first));
        }
        assert!(render("this is not a diagram", style, &fonts).is_none());
    }
}
