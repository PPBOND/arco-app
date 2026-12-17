//! Text cut to what one row can draw: long messages into parts, titles onto one line. Pure
//! functions, tested without a window.
//!
//! Makepad rasterizes the glyphs of a phone screen at 128 pixels per em into one 4096 × 4096
//! atlas, which holds about 900 distinct Chinese characters. A row lays out all of its text, also
//! the part scrolled out of view, and when one frame needs more glyphs than the atlas holds,
//! Makepad clears the atlas and redraws everything, which needs them all again: the text turns to
//! fragments of other glyphs and the app redraws without end. A row therefore never carries more
//! than [`PART_WEIGHT`].

use unicode_segmentation::UnicodeSegmentation;

/// Limit both glyph count and height. A newline consumes about one phone line,
/// even if the preceding line has only a few characters.
pub const PART_WEIGHT: usize = 192;

const BUDGET: usize = PART_WEIGHT * 8;

const BREAK: usize = 112;

/// Punctuation that closes or ends something, which no line starts with. The same set as the
/// line breaking of `third_party/makepad-draw/src/text/layouter.rs`: a part starts a new row, so
/// a cut between parts must follow the rule too.
fn no_break_before(ch: char) -> bool {
    matches!(
        ch,
        '，' | '。' | '、' | '；' | '：' | '！' | '？' | '）' | '」' | '』' | '】' | '》' | '〉'
            | '〕' | '］' | '｝' | '〗' | '〙' | '〛' | '”' | '’' | '…' | '‥' | '・' | '·'
            | '％' | '．' | ',' | '.' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '%'
    )
}

fn char_cost(ch: char) -> usize {
    match ch {
        '\n' => BREAK,
        '\t' => 16,
        _ if ch.is_ascii() => 4,
        _ => 8,
    }
}

fn eighths(text: &str) -> usize {
    text.chars().map(char_cost).sum()
}

/// The weight of a text, in characters of a Chinese-like script.
#[cfg(test)]
pub fn weight(text: &str) -> usize {
    eighths(text).div_ceil(8)
}

/// Markdown in parts that are each drawn as a row. Parts end between blocks where they can. A
/// fenced code block too heavy for one part is cut between its lines and every piece fenced
/// again; a paragraph or list too heavy is cut between lines, then after sentences, and only
/// when a sentence alone is too heavy, inside it. An indented block stays with the block before
/// it, since at the start of a part it would read as code.
pub fn markdown_parts(text: &str) -> Vec<String> {
    if eighths(text) <= BUDGET {
        return vec![text.to_owned()];
    }
    if simple_paragraph(text) {
        return sentences(text, BUDGET);
    }
    let mut packer = Packer::new("\n\n");
    for block in blocks(text) {
        match block {
            Block::Code { open, close, body } => {
                for piece in code_pieces(open, close, &body) {
                    packer.add(piece);
                }
            }
            Block::Text(lines) => {
                for (index, piece) in line_pieces(&lines, "\n").into_iter().enumerate() {
                    // A continuation loses its list marker at a row boundary. Its indentation
                    // would turn it into an unrelated Markdown code block.
                    packer.add(if index > 0 && indented(&piece) {
                        piece.trim_start().to_owned()
                    } else {
                        piece
                    });
                }
            }
        }
    }
    packer.finish()
}

/// A single paragraph without any of the markers rewritten by agent_markdown.
/// A newline, image, table, heading or task list needs full block context.
pub fn simple_paragraph(text: &str) -> bool {
    !text.contains(['\r', '\n', '[', ']', '|', '#', '`', '~'])
        && !text.starts_with([' ', '\t'])
}

/// Earlier cuts of a single long line are stable. Re-split the last part only,
/// including a sentence boundary that was previously below the split threshold.
pub fn append_paragraph(parts: &mut Vec<String>, delta: &str) {
    let last = parts.last_mut().unwrap();
    last.push_str(delta);
    if eighths(last) > BUDGET || parts.len() > 1 {
        let tail = parts.pop().unwrap();
        parts.extend(sentences(&tail, BUDGET));
    }
}

/// Plain text, as a user message or a tool's output reads, in parts that are each drawn as a
/// row: cut between lines, then after sentences, then inside a sentence.
pub fn plain_parts(text: &str) -> Vec<String> {
    if eighths(text) <= BUDGET {
        return vec![text.to_owned()];
    }
    let lines: Vec<&str> = text.lines().collect();
    let mut packer = Packer::new("\n");
    for piece in line_pieces(&lines, "\n") {
        packer.add(piece);
    }
    // A part of blank lines alone would draw as an empty block.
    let mut parts = packer.finish();
    parts.retain(|part| !part.trim().is_empty());
    parts
}

/// About how many columns of [`one_line`] fit in `width` layout units of text at `font_pt`
/// points: an ASCII letter of the app's fonts is a little over half an em wide.
pub fn columns(width: f64, font_pt: f64) -> usize {
    let column = font_pt * 4.0 / 3.0 * 0.56;
    (width.max(0.0) / column).floor() as usize
}

/// A title as one line, the way a browser shows one: runs of white space and line breaks read
/// as one space, and past `columns` (a Chinese character counts two) it ends in "…".
pub fn one_line(text: &str, columns: usize) -> String {
    let mut out = String::with_capacity(text.len().min(columns * 3 + 3));
    let mut used = 0;
    let mut space = false;
    for ch in text.trim().chars() {
        if ch.is_whitespace() {
            space = true;
            continue;
        }
        let width = if ch.is_ascii() { 1 } else { 2 };
        let gap = usize::from(space && !out.is_empty());
        if used + gap + width > columns {
            // Room for the ellipsis: drop characters until it fits.
            while used + 1 > columns {
                match out.pop() {
                    Some(last) => used -= if last.is_ascii() { 1 } else { 2 },
                    None => break,
                }
            }
            let trimmed = out.trim_end().len();
            out.truncate(trimmed);
            out.push('…');
            return out;
        }
        if gap == 1 {
            out.push(' ');
        }
        space = false;
        out.push(ch);
        used += gap + width;
    }
    out
}

/// Pieces joined into parts of at most [`BUDGET`], in order.
struct Packer {
    joint: &'static str,
    parts: Vec<String>,
    part: String,
    weight: usize,
}

impl Packer {
    fn new(joint: &'static str) -> Self {
        Self {
            joint,
            parts: Vec::new(),
            part: String::new(),
            weight: 0,
        }
    }

    fn add(&mut self, piece: String) {
        let weight = eighths(&piece);
        if !self.part.is_empty() && self.weight + eighths(self.joint) + weight > BUDGET {
            self.parts.push(std::mem::take(&mut self.part));
            self.weight = 0;
        }
        if !self.part.is_empty() {
            self.part.push_str(self.joint);
            self.weight += eighths(self.joint);
        }
        self.part.push_str(&piece);
        self.weight += weight;
    }

    fn finish(mut self) -> Vec<String> {
        if !self.part.is_empty() || self.parts.is_empty() {
            self.parts.push(self.part);
        }
        self.parts
    }
}

enum Block<'a> {
    Code {
        open: &'a str,
        close: Option<&'a str>,
        body: Vec<&'a str>,
    },
    Text(Vec<&'a str>),
}

/// The opening run of a code fence: three or more backticks or tildes.
fn fence(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let marker = trimmed
        .chars()
        .next()
        .filter(|ch| *ch == '`' || *ch == '~')?;
    let run = trimmed.len() - trimmed.trim_start_matches(marker).len();
    (run >= 3).then(|| &trimmed[..run])
}

fn closes(line: &str, open: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with(open) && trimmed.chars().all(|ch| open.starts_with(ch))
}

fn indented(line: &str) -> bool {
    line.starts_with('\t') || line.starts_with("  ")
}

/// The blocks of Markdown: fenced code, and runs of lines between blank lines.
fn blocks(text: &str) -> Vec<Block<'_>> {
    let mut blocks = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let mut lines = text.lines();
    let mut blank_before = false;
    while let Some(line) = lines.next() {
        if let Some(open) = fence(line) {
            if !current.is_empty() {
                blocks.push(Block::Text(std::mem::take(&mut current)));
            }
            let mut body = Vec::new();
            let mut close = None;
            for next in lines.by_ref() {
                if closes(next, open) {
                    close = Some(next);
                    break;
                }
                body.push(next);
            }
            blocks.push(Block::Code {
                open: line,
                close,
                body,
            });
            blank_before = false;
            continue;
        }
        if line.trim().is_empty() {
            if !current.is_empty() {
                blocks.push(Block::Text(std::mem::take(&mut current)));
            }
            blank_before = true;
            continue;
        }
        if current.is_empty()
            && blank_before
            && indented(line)
            && let Some(Block::Text(previous)) = blocks.last_mut()
        {
            // A later paragraph of a list item: keep it with its item.
            previous.push("");
            current = std::mem::take(previous);
            blocks.pop();
        }
        blank_before = false;
        current.push(line);
    }
    if !current.is_empty() {
        blocks.push(Block::Text(current));
    }
    blocks
}

/// A fenced code block as pieces of at most [`BUDGET`], each fenced on its own.
fn code_pieces(open: &str, close: Option<&str>, body: &[&str]) -> Vec<String> {
    let whole = || {
        let mut lines = vec![open];
        lines.extend_from_slice(body);
        lines.extend(close);
        lines.join("\n")
    };
    let fences = eighths(open) + close.map_or(eighths(open), eighths) + 2 * BREAK;
    if fences + body.iter().map(|line| eighths(line) + BREAK).sum::<usize>() <= BUDGET {
        return vec![whole()];
    }
    let close_line = close.unwrap_or_else(|| {
        open.trim_start()
            .split(|ch: char| ch != '`' && ch != '~')
            .next()
            .unwrap_or("```")
    });
    // A pathological info string or fence must not be repeated on every row.
    if fences > BUDGET / 2 {
        return line_pieces(&whole().lines().collect::<Vec<_>>(), "\n");
    }
    let room = BUDGET - fences;
    let pieces = line_pieces_with_limit(body, "\n", room);
    let mut out = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    let mut weight = 0;
    for piece in pieces {
        let piece_weight = eighths(&piece) + BREAK;
        if !lines.is_empty() && weight + piece_weight > room {
            out.push(format!("{open}\n{}\n{close_line}", lines.join("\n")));
            lines.clear();
            weight = 0;
        }
        weight += piece_weight;
        lines.push(piece);
    }
    // The last piece keeps the block's own end: none while it still streams in.
    let tail = lines.join("\n");
    out.push(match close {
        Some(close) => format!("{open}\n{tail}\n{close}"),
        None => format!("{open}\n{tail}"),
    });
    out
}

/// Lines as pieces of at most [`BUDGET`]: whole lines joined while they fit, a line too heavy on
/// its own cut into sentences.
fn line_pieces(lines: &[&str], joint: &str) -> Vec<String> {
    line_pieces_with_limit(lines, joint, BUDGET)
}
fn line_pieces_with_limit(lines: &[&str], joint: &str, limit: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut piece = String::new();
    let mut weight = 0;
    for line in lines {
        let line_weight = eighths(line);
        if line_weight > limit {
            if !piece.is_empty() {
                out.push(std::mem::take(&mut piece));
                weight = 0;
            }
            out.extend(sentences(line, limit));
            continue;
        }
        if !piece.is_empty() && weight + line_weight + BREAK > limit {
            out.push(std::mem::take(&mut piece));
            weight = 0;
        }
        if !piece.is_empty() {
            piece.push_str(joint);
            weight += BREAK;
        }
        piece.push_str(line);
        weight += line_weight;
    }
    if !piece.is_empty() {
        out.push(piece);
    }
    out
}

/// One long line cut after sentence ends once a piece is three quarters full, and inside a
/// sentence only when a piece is full.
fn sentences(line: &str, limit: usize) -> Vec<String> {
    const ENDS: &[char] = &['。', '！', '？', '；', '…', '.', '!', '?', ';'];
    let closing = |grapheme: &str| grapheme.starts_with(no_break_before);
    let mut out: Vec<String> = Vec::new();
    let mut piece = String::new();
    let mut weight = 0;
    // The weight of the piece pushed last.
    let mut last_weight = 0;
    // Whole characters as the reader sees them: an accent with its letter, a flag, a keycap or
    // an emoji with its variation selector are never cut apart.
    let mut graphemes = line.graphemes(true).peekable();
    while let Some(grapheme) = graphemes.next() {
        let width = eighths(grapheme);
        // A space right after a cut stays with the piece before it, where the end of a line
        // hides it, instead of indenting the next piece.
        if piece.is_empty()
            && grapheme == " "
            && last_weight + width <= limit
            && let Some(last) = out.last_mut()
        {
            last.push(' ');
            last_weight += width;
            continue;
        }
        if weight + width > limit {
            // A piece starts a row, and no row starts with a closing mark: the characters before
            // the mark go along into the next piece, up to one that can start a row and only as
            // many as keep both under the limit. A run of closing marks too long for that is
            // cut where it must be.
            let mut carried = String::new();
            if closing(grapheme) {
                while let Some((at, last)) = piece.grapheme_indices(true).next_back() {
                    if at == 0 || eighths(&carried) + eighths(last) + width > limit {
                        break;
                    }
                    let last = piece.split_off(at);
                    carried.insert_str(0, &last);
                    if !closing(&last) {
                        break;
                    }
                }
                // Marks alone would still start the next piece: leave them where they were.
                if closing(&carried) {
                    piece.push_str(&carried);
                    carried.clear();
                }
            }
            let carried_weight = eighths(&carried);
            last_weight = weight - carried_weight;
            out.push(std::mem::take(&mut piece));
            piece = carried;
            weight = carried_weight;
        }
        piece.push_str(grapheme);
        weight += width;
        // Nor is a sentence cut off from a closing mark that follows its end.
        let closing_next = graphemes.peek().is_some_and(|next| closing(next));
        if grapheme.starts_with(ENDS) && weight * 4 >= limit * 3 && !closing_next {
            last_weight = weight;
            out.push(std::mem::take(&mut piece));
            weight = 0;
        }
    }
    if !piece.is_empty() {
        out.push(piece);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chinese(count: usize) -> String {
        // Distinct common characters, as the worst case of a long reply.
        (0..count)
            .map(|index| char::from_u32(0x4E00 + index as u32).unwrap())
            .collect()
    }

    #[test]
    fn incremental_cuts_match_a_complete_paragraph() {
        let mut text = String::new();
        let mut parts = vec![String::new()];
        for delta in ["a", &chinese(150), "。", &chinese(42), "b", &chinese(500), "!", "c"] {
            text.push_str(delta);
            append_paragraph(&mut parts, delta);
            assert_eq!(parts, markdown_parts(&text));
        }
        let fence = format!("```{}\nx\n```", chinese(800));
        assert!(markdown_parts(&fence).iter().all(|part| weight(part) <= PART_WEIGHT));
    }

    /// No part starts with a closing mark: the character before it goes along, and no part
    /// grows past the weight for it.
    #[test]
    fn no_part_starts_with_a_closing_mark() {
        for text in [
            format!("{}，乙", "甲".repeat(192)),
            format!("{}」，乙", "甲".repeat(191)),
            format!("{}。」{}", chinese(150), chinese(200)),
            format!("{}a\u{301}，b", "甲".repeat(191)),
        ] {
            let parts = plain_parts(&text);
            assert!(parts.len() > 1, "{text}");
            assert_eq!(parts.concat(), text);
            for part in &parts {
                assert!(!part.starts_with(no_break_before), "{part}");
                assert!(weight(part) <= PART_WEIGHT, "{}", weight(part));
            }
        }
        // The accent stays with its letter.
        let parts = plain_parts(&format!("{}a\u{301}，b", "甲".repeat(191)));
        assert!(parts[1].starts_with("a\u{301}，"), "{:?}", parts[1]);
    }

    /// Whole characters as the reader sees them are never cut apart: a flag, a keycap, an emoji
    /// with its variation selector at a sentence's end. A run of closing marks longer than a
    /// part is cut where it must be, still under the weight.
    #[test]
    fn parts_end_between_whole_characters() {
        let flag = "\u{1F1E8}\u{1F1F3}";
        let parts = plain_parts(&format!("{}{flag}乙", "甲".repeat(191)));
        assert!(parts[1].starts_with(flag), "{:?}", parts[1]);
        let keycap = "1\u{FE0F}\u{20E3}";
        let parts = plain_parts(&format!("{}x{keycap}乙", "甲".repeat(190)));
        assert!(parts.iter().any(|part| part.starts_with(keycap)), "{parts:?}");
        let parts = plain_parts(&format!("{}!\u{FE0F}{}", "甲".repeat(150), "乙".repeat(80)));
        assert!(parts[0].ends_with("!\u{FE0F}"), "{:?}", parts[0]);
        let run = format!("甲{}", "，".repeat(192));
        let parts = plain_parts(&run);
        assert_eq!(parts.concat(), run);
        assert!(parts.iter().all(|part| weight(part) <= PART_WEIGHT));
    }

    #[test]
    fn short_text_stays_one_part() {
        assert_eq!(markdown_parts("一段话"), ["一段话"]);
        assert_eq!(plain_parts("hello"), ["hello"]);
        assert_eq!(markdown_parts(""), [""]);
    }

    #[test]
    fn every_part_of_a_long_reply_stays_under_the_weight() {
        let long = format!(
            "# 标题\n\n{}\n\n- 第一项{}\n- 第二项\n\n```rust\n{}\n```\n\n{}。{}。",
            chinese(500),
            chinese(100),
            (0..400)
                .map(|line| format!("let x{line} = {line};"))
                .collect::<Vec<_>>()
                .join("\n"),
            chinese(200),
            chinese(300),
        );
        let parts = markdown_parts(&long);
        assert!(parts.len() > 3, "{} parts", parts.len());
        for part in &parts {
            assert!(
                eighths(part) <= BUDGET + 64,
                "part of weight {}",
                weight(part)
            );
        }
        // Apart from the fences added around code pieces, no character is lost or doubled.
        let content = |text: &str| -> String {
            text.lines()
                .filter(|line| fence(line).is_none())
                .flat_map(str::chars)
                .filter(|ch| !ch.is_whitespace())
                .collect()
        };
        let joined: String = parts.iter().map(|part| content(part)).collect();
        assert_eq!(joined, content(&long));
    }

    #[test]
    fn code_is_cut_between_lines_and_fenced_again() {
        let code: Vec<String> = (0..2000).map(|line| format!("line {line}")).collect();
        let text = format!("```text\n{}\n```", code.join("\n"));
        let parts = markdown_parts(&text);
        assert!(parts.len() > 1);
        for part in &parts {
            assert!(part.starts_with("```text\n"), "{part:.20}");
            assert!(part.ends_with("\n```"));
        }
        let lines: Vec<&str> = parts
            .iter()
            .flat_map(|part| part.lines())
            .filter(|line| !line.starts_with("```"))
            .collect();
        assert_eq!(lines.len(), 2000);
        assert_eq!(lines[1999], "line 1999");
    }

    #[test]
    fn a_streaming_code_block_keeps_its_open_end() {
        let text = format!(
            "```\n{}",
            (0..3000)
                .map(|n| format!("{n}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        let parts = markdown_parts(&text);
        assert!(parts.len() > 1);
        assert!(parts[0].ends_with("\n```"));
        assert!(!parts.last().unwrap().ends_with("\n```"));
    }

    #[test]
    fn a_list_items_later_paragraph_stays_with_it() {
        let item = format!("1. {}", chinese(150));
        let text = format!("{item}\n\n    {}\n\n{}", chinese(100), chinese(200));
        let parts = markdown_parts(&text);
        assert!(parts.iter().all(|part| !part.starts_with("    ")));
    }

    #[test]
    fn a_long_sentence_is_cut_inside() {
        let parts = plain_parts(&chinese(1000));
        assert!(parts.len() >= 4);
        assert!(parts.iter().all(|part| eighths(part) <= BUDGET));
        assert_eq!(parts.concat(), chinese(1000));
    }

    #[test]
    fn a_tall_block_is_split_even_with_few_glyphs() {
        let input = "x\n".repeat(400);
        for parts in [
            plain_parts(&input),
            markdown_parts(&format!("```\n{input}```")),
        ] {
            assert!(parts.len() > 20);
            assert!(parts.iter().all(|p| p.lines().count() <= 15));
            assert_eq!(parts.concat().matches('x').count(), 400);
        }
    }
    #[test]
    fn titles_read_as_one_line() {
        assert_eq!(one_line("  Fix   the\nbuild  ", 40), "Fix the build");
        assert_eq!(one_line("目前是否正常", 40), "目前是否正常");
        assert_eq!(one_line("一二三四五六七八九十", 10), "一二三四…");
        assert_eq!(one_line("abcdefghij", 6), "abcde…");
        assert_eq!(one_line("abc def", 6), "abc d…");
        assert_eq!(one_line("", 6), "");
        let raw = r#"","Execute · · \"C:\\\\Users\\\\z00254\\\\AppData"#;
        assert!(one_line(raw, 20).chars().count() <= 20);
    }
}
