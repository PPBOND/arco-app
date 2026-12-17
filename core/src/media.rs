//! Images a conversation carries inline: in the user's messages, in tool results and as `data:`
//! links in the agent's Markdown. The screens decode them for display; nothing is fetched.

use arco_proto::{ContentBlock, Item, ItemKind, ToolContent};
use base64::{Engine, engine::general_purpose::STANDARD};

/// One inline image: its declared type and its base64 payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InlineImage<'a> {
    pub mime_type: &'a str,
    pub data: &'a str,
}

/// The inline images of a timeline item, in order. Images the host only names by URI are left
/// out: the phone has no way to load them.
pub fn item_images(item: &Item) -> Vec<InlineImage<'_>> {
    match &item.kind {
        ItemKind::UserMessage { content } => content
            .iter()
            .filter_map(|block| match block {
                ContentBlock::Image {
                    mime_type,
                    data: Some(data),
                    ..
                } => Some(InlineImage { mime_type, data }),
                _ => None,
            })
            .collect(),
        ItemKind::ToolCall(call) => call
            .content
            .iter()
            .filter_map(|content| match content {
                ToolContent::Image { mime_type, data } => Some(InlineImage { mime_type, data }),
                _ => None,
            })
            .collect(),
        ItemKind::AgentMessage { text, .. } => markdown_images(text),
        _ => Vec::new(),
    }
}

/// The `![…](data:image/…;base64,…)` images of Markdown text, in order. A link still streaming
/// in, without its closing parenthesis, is not an image yet.
pub fn markdown_images(text: &str) -> Vec<InlineImage<'_>> {
    markdown_image_spans(text)
        .into_iter()
        .filter_map(|span| data_uri(span.target))
        .collect()
}

/// One `![alt](target)` of Markdown text, by its byte range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageSpan<'a> {
    pub start: usize,
    pub end: usize,
    pub alt: &'a str,
    pub target: &'a str,
}

/// The images of Markdown text outside code, in order: `![alt](target)` and nothing else, so a
/// plain `[link](data:…)` or an example inside a code block or a code span is no image. A
/// `data:` target may run over line breaks; any other ends on its line.
pub fn markdown_image_spans(text: &str) -> Vec<ImageSpan<'_>> {
    if !text.contains("![") {
        return Vec::new();
    }
    let code = code_ranges(text);
    let in_code = |at: usize| {
        let next = code.partition_point(|range| range.end <= at);
        code.get(next).is_some_and(|range| range.start <= at)
    };
    let mut spans = Vec::new();
    let mut from = 0;
    while let Some(found) = text[from..].find("![") {
        let start = from + found;
        let after = start + 2;
        from = after;
        if in_code(start) {
            continue;
        }
        let line_end = text[after..].find('\n').map_or(text.len(), |at| after + at);
        let Some(close) = text[after..line_end].find("](") else {
            continue;
        };
        let target_start = after + close + 2;
        let limit = if text[target_start..].starts_with("data:") {
            text.len()
        } else {
            line_end
        };
        let Some(length) = text[target_start..limit].find(')') else {
            continue;
        };
        let end = target_start + length + 1;
        spans.push(ImageSpan {
            start,
            end,
            alt: text[after..after + close].trim(),
            target: text[target_start..target_start + length].trim(),
        });
        from = end;
    }
    spans
}

/// The byte ranges of Markdown code, in order: fenced blocks (an unclosed one runs to the end)
/// and code spans.
fn code_ranges(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut fence: Option<(u8, usize, usize)> = None;
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let end = start + line.len();
        let trimmed = line.trim_start();
        let marker = trimmed
            .bytes()
            .next()
            .filter(|byte| *byte == b'`' || *byte == b'~');
        let run = marker.map_or(0, |marker| {
            trimmed.bytes().take_while(|byte| *byte == marker).count()
        });
        match fence {
            Some((open, length, from)) => {
                if marker == Some(open)
                    && run >= length
                    && trimmed.trim_end().bytes().all(|byte| byte == open)
                {
                    ranges.push(from..end);
                    fence = None;
                }
            }
            None if run >= 3 => fence = marker.map(|marker| (marker, run, start)),
            None => code_spans(line, start, &mut ranges),
        }
        start = end;
    }
    if let Some((_, _, from)) = fence {
        ranges.push(from..text.len());
    }
    ranges
}

fn code_spans(line: &str, base: usize, ranges: &mut Vec<std::ops::Range<usize>>) {
    let bytes = line.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'`' {
            at += 1;
            continue;
        }
        let run = bytes[at..].iter().take_while(|byte| **byte == b'`').count();
        let ticks = &line[at..at + run];
        match line[at + run..].find(ticks) {
            Some(close) => {
                let end = at + run + close + run;
                ranges.push(base + at..base + end);
                at = end;
            }
            None => at += run,
        }
    }
}

/// `data:<type>;base64,<payload>` as an inline image.
pub fn data_uri(uri: &str) -> Option<InlineImage<'_>> {
    let body = uri.trim().strip_prefix("data:")?;
    let (header, data) = body.split_once(',')?;
    let mime_type = header.strip_suffix(";base64")?;
    (mime_type.starts_with("image/") && !data.is_empty()).then_some(InlineImage { mime_type, data })
}

/// The bytes of a base64 payload. Line breaks inside it are allowed.
pub fn decode(data: &str) -> Option<Vec<u8>> {
    let compact: String;
    let data = if data.contains(char::is_whitespace) {
        compact = data.split_whitespace().collect();
        compact.as_str()
    } else {
        data
    };
    STANDARD.decode(data).ok().filter(|bytes| !bytes.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_images_take_only_data_links() {
        let text = "See ![chart](data:image/png;base64,iVBO) and ![x](https://example.test/a.png)\n\
                    then ![](data:image/jpeg;base64,/9j/) and ![bad](data:text/plain;base64,aGk=)";
        let images = markdown_images(text);
        assert_eq!(
            images,
            [
                InlineImage {
                    mime_type: "image/png",
                    data: "iVBO"
                },
                InlineImage {
                    mime_type: "image/jpeg",
                    data: "/9j/"
                },
            ]
        );
        assert_eq!(data_uri("data:image/png,raw"), None);
        // Half of a streamed link is no picture yet.
        assert_eq!(markdown_images("![x](data:image/png;base64,iVB"), []);
    }

    #[test]
    fn only_image_syntax_outside_code_is_an_image() {
        let text = "a [link](data:image/png;base64,AAAA) b\n\
                    `![inline](data:image/png;base64,BBBB)`\n\
                    ```md\n![fenced](data:image/png;base64,CCCC)\n```\n\
                    ![real](data:image/png;base64,DD\nDD) and ![web](https://x.test/a.png)";
        let spans = markdown_image_spans(text);
        assert_eq!(
            spans.iter().map(|span| span.alt).collect::<Vec<_>>(),
            ["real", "web"]
        );
        assert_eq!(&text[spans[0].start..spans[0].start + 7], "![real]");
        assert!(text[..spans[0].end].ends_with("DD)"));
        assert_eq!(markdown_images(text).len(), 1);
        // An unclosed fence hides everything after it.
        assert_eq!(
            markdown_image_spans("```\n![x](data:image/png;base64,AA)"),
            []
        );
        // A web address does not run over a line break.
        assert_eq!(markdown_image_spans("![x](https://x.test/a\n.png)"), []);
    }

    #[test]
    fn payloads_decode_across_line_breaks() {
        assert_eq!(decode("aGVs\nbG8=").as_deref(), Some(&b"hello"[..]));
        assert_eq!(decode("not base64!"), None);
        assert_eq!(decode(""), None);
    }
}
