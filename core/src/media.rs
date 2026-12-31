//! Inline and project images in user messages, tool results and agent Markdown.

use arco_proto::{ContentBlock, Item, ItemKind, ToolCall, ToolContent, ToolStatus};
use base64::{Engine, engine::general_purpose::STANDARD};

/// The longest side of a picture in the conversation, in pixels.
pub const THUMB_SIDE: u32 = 480;
/// The longest side of a picture in the viewer and in the file preview.
pub const FULL_SIDE: u32 = 2048;

/// Normalize host paths on the phone before passing them to workspace.readFile.
pub fn image_path(cwd: &str, href: &str) -> Option<String> {
    file_path(cwd, href).filter(|path| image_mime(path).is_some())
}

/// Only the current project can supply a file named in a Markdown link.
pub fn file_path(cwd: &str, href: &str) -> Option<String> {
    if href.len() > 4096 || cwd.is_empty() {
        return None;
    }
    let raw = href.split(['?', '#']).next()?.trim();
    let mut bytes = raw.bytes();
    let mut decoded = Vec::with_capacity(raw.len());
    while let Some(b) = bytes.next() {
        decoded.push(if b == b'%' {
            let mut digit = || (bytes.next()? as char).to_digit(16).map(|n| n as u8);
            digit()? * 16 + digit()?
        } else {
            b
        });
    }
    let decoded = String::from_utf8(decoded).ok()?;
    if let Some(path) = decoded.strip_prefix("file://") {
        project_path(cwd, path, true)
    } else {
        project_path(cwd, &decoded, false)
    }
}

/// Whether an image tool reports a saved file in place of inline pixels.
pub fn has_tool_image_reference(call: &ToolCall) -> bool {
    matches!(call.name.as_deref(), Some("imageGeneration" | "imageView"))
        && !call.locations.is_empty()
        && !call
            .content
            .iter()
            .any(|content| matches!(content, ToolContent::Image { .. }))
}

/// The saved image of a completed tool call, relative to the current project. A location stores
/// a literal filename, including any percent, hash or question-mark characters it contains.
pub fn tool_image_path(cwd: &str, call: &ToolCall) -> Option<String> {
    if call.status != ToolStatus::Completed || !has_tool_image_reference(call) {
        return None;
    }
    call.locations
        .iter()
        .filter_map(|location| project_path(cwd, &location.path, false))
        .find(|path| image_mime(path).is_some())
}

fn normalized_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    if let Some(unc) = path.strip_prefix("//?/UNC/") {
        format!("//{unc}")
    } else if let Some(drive_path) = path
        .strip_prefix("//?/")
        .filter(|path| path.as_bytes().get(1..3) == Some(b":/"))
    {
        drive_path.to_owned()
    } else {
        path
    }
}

fn project_path(cwd: &str, path: &str, file_url: bool) -> Option<String> {
    if path.len() > 4096 || cwd.is_empty() {
        return None;
    }
    let root = normalized_path(cwd);
    let root = root.trim_end_matches('/');
    let windows = root.as_bytes().get(1) == Some(&b':') || root.starts_with("//");
    let path = normalized_path(path);
    let path = if windows && path.starts_with('/') && path.as_bytes().get(2) == Some(&b':') {
        &path[1..]
    } else {
        path.as_str()
    };
    let prefix = format!("{root}/");
    let inside = path.get(..prefix.len()).is_some_and(|p| {
        if windows {
            p.eq_ignore_ascii_case(&prefix)
        } else {
            p == prefix
        }
    });
    let relative = if inside { &path[prefix.len()..] } else { path };
    if file_url && !inside {
        return None;
    }
    let relative = relative
        .split('/')
        .filter(|p| *p != ".")
        .collect::<Vec<_>>()
        .join("/");
    relative_file(&relative).then_some(relative)
}

pub(crate) fn relative_image(path: &str) -> bool {
    relative_file(path) && image_mime(path).is_some()
}

fn relative_file(path: &str) -> bool {
    path.len() <= 4096
        && !path.starts_with(['/', '~'])
        && !path.contains([':', '\\'])
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|p| !matches!(p.trim(), "" | "." | ".."))
}

/// The MIME type of a supported project picture, from its filename.
pub fn image_mime(path: &str) -> Option<&'static str> {
    let (_, ext) = path.rsplit_once('.')?;
    [
        ("png", "image/png"),
        ("jpg", "image/jpeg"),
        ("jpeg", "image/jpeg"),
        ("webp", "image/webp"),
        ("gif", "image/gif"),
    ]
    .into_iter()
    .find_map(|(suffix, mime)| ext.eq_ignore_ascii_case(suffix).then_some(mime))
}

/// One inline image: its declared type and its base64 payload, which is empty when the page left
/// it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InlineImage<'a> {
    pub mime_type: &'a str,
    pub data: &'a str,
}

/// The inline images of a timeline item, in order. Images the host only names by URI are left
/// out: the phone has no way to load them.
pub fn item_images(item: &Item) -> Vec<InlineImage<'_>> {
    match &item.kind {
        ItemKind::AgentMessage { text, .. } => markdown_images(text),
        _ => content_images(item)
            .into_iter()
            .map(|(_, image)| image)
            .collect(),
    }
}

/// The images in the content of a message or tool call, with their places there.
fn content_images(item: &Item) -> Vec<(usize, InlineImage<'_>)> {
    match &item.kind {
        ItemKind::UserMessage { content, .. } => content
            .iter()
            .enumerate()
            .filter_map(|(place, block)| match block {
                ContentBlock::Image {
                    mime_type,
                    data: Some(data),
                    ..
                } => Some((place, InlineImage { mime_type, data })),
                _ => None,
            })
            .collect(),
        ItemKind::ToolCall(call) => call
            .content
            .iter()
            .enumerate()
            .filter_map(|(place, content)| match content {
                ToolContent::Image { mime_type, data } => {
                    Some((place, InlineImage { mime_type, data }))
                }
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Where the host has the `index`-th of [`item_images`], when the page left it out: its place in
/// the item's content.
pub fn left_out_image(item: &Item, index: usize) -> Option<u32> {
    let images = content_images(item);
    let (place, _) = images
        .get(index)
        .filter(|(_, image)| image.data.is_empty())?;
    u32::try_from(*place).ok()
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
    use arco_proto::{ToolKind, ToolLocation};

    #[test]
    fn file_links_are_relative_to_the_host_project() {
        let cwd = r"C:\work\app";
        for url in [
            "./out/my%20clip.mp4",
            "file:///C:/work/app/out/my%20clip.mp4",
            "c:/WORK/app/out/my%20clip.mp4#t=5",
        ] {
            assert_eq!(file_path(cwd, url).as_deref(), Some("out/my clip.mp4"));
            assert_eq!(image_path(cwd, url), None);
        }
        assert_eq!(
            file_path("/work", "target/a.zip").as_deref(),
            Some("target/a.zip")
        );
        for url in [
            "%2e%2e%2fother",
            "file:///c:/else/x",
            "https://host/file",
            "javascript:alert(1)",
            "intent://a",
            "//host/file",
            "#heading",
            "x%00y",
        ] {
            assert!(file_path(cwd, url).is_none(), "{url}");
        }
    }

    #[test]
    fn image_links_stay_inside_the_current_host_project() {
        let cwd = r"C:\Users\me\project";
        for link in [
            "C:/Users/me/project/build/a%20b.png",
            "file:///c:/USERS/me/project/build/a%20b.png",
            "./build/a%20b.png#top",
        ] {
            assert_eq!(image_path(cwd, link).as_deref(), Some("build/a b.png"));
        }
        for link in [
            "C:/Users/me/project2/a.png",
            "%2e%2e/a.png",
            r"..\a.png",
            "//server/a.png",
            "file://server/a.png",
            "https://example.test/a.png",
            "a.txt",
            "a%00.png",
        ] {
            assert_eq!(image_path(cwd, link), None);
        }
        assert_eq!(image_path("/work", "/work/a.png").as_deref(), Some("a.png"));
        assert_eq!(
            image_path("/work", "images/play.webp?version=1").as_deref(),
            Some("images/play.webp")
        );
        assert_eq!(
            image_path("/work", "images/play.GIF#top").as_deref(),
            Some("images/play.GIF")
        );
    }

    #[test]
    fn saved_tool_images_use_literal_names_and_stay_inside_the_project() {
        let mut call = ToolCall {
            call_id: "generated".into(),
            kind: ToolKind::Other,
            name: Some("imageGeneration".into()),
            title: "Generated image".into(),
            status: ToolStatus::Completed,
            input: None,
            output: None,
            content: Vec::new(),
            locations: vec![ToolLocation {
                path: String::new(),
                line: None,
            }],
            child_thread_ids: Vec::new(),
        };
        let cwd = r"C:\Work\Arco";
        for (location, relative) in [
            (
                r"c:\work\ARCO\output\art #1%20.webp",
                "output/art #1%20.webp",
            ),
            (r"\\?\C:\Work\Arco\output\start.GIF", "output/start.GIF"),
            ("output/result#first.png", "output/result#first.png"),
        ] {
            call.locations[0].path = location.into();
            assert_eq!(tool_image_path(cwd, &call).as_deref(), Some(relative));
        }
        for location in [
            r"C:\Work\ArcoElsewhere\output.png",
            r"C:\Work\Arco\..\output.png",
            r"\\?\output.png",
            "/work/output.png",
            "~/output.png",
            "file:///C:/Work/Arco/output.png",
        ] {
            call.locations[0].path = location.into();
            assert_eq!(tool_image_path(cwd, &call), None);
        }
        call.locations[0].path = "inside.gif".into();
        call.status = ToolStatus::InProgress;
        assert_eq!(tool_image_path(cwd, &call), None);
        call.status = ToolStatus::Completed;
        call.name = Some("commandExecution".into());
        assert_eq!(tool_image_path(cwd, &call), None);
        call.name = Some("imageGeneration".into());
        call.content.push(ToolContent::Image {
            mime_type: "image/png".into(),
            data: "AAAA".into(),
        });
        assert_eq!(tool_image_path(cwd, &call), None);
    }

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
