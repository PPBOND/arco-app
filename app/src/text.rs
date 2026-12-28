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
/// A short token count: 980, 14.2k, 1.25M, 376M, 3.10B.
pub fn compact(count: u64) -> String {
    let (value, unit) = match count {
        0..1_000 => return count.to_string(),
        1_000..999_950 => return format!("{:.1}k", count as f64 / 1e3),
        999_950..999_500_000 => (count as f64 / 1e6, "M"),
        _ => (count as f64 / 1e9, "B"),
    };
    // Three digits say enough.
    let decimals = match value {
        ..9.995 => 2,
        9.995..99.95 => 1,
        _ => 0,
    };
    format!("{value:.decimals$}{unit}")
}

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
    let mut parts = Vec::new();
    let mut packer = Packer::new("\n\n");
    for block in blocks(text) {
        match block {
            Block::Code { open, close, body } => {
                for piece in code_pieces(open, close, &body) {
                    packer.add(&mut parts, piece);
                }
            }
            Block::Text(lines) => {
                for (index, piece) in line_pieces(&lines, "\n").into_iter().enumerate() {
                    // A continuation loses its list marker at a row boundary. Its indentation
                    // would turn it into an unrelated Markdown code block.
                    let piece = if index > 0 && indented(&piece) {
                        piece.trim_start().to_owned()
                    } else {
                        piece
                    };
                    packer.add(&mut parts, piece);
                }
            }
        }
    }
    packer.finish(&mut parts);
    parts
}

const NON_PARAGRAPH: [char; 8] = ['\r', '\n', '[', ']', '|', '#', '`', '~'];

fn simple_paragraph(text: &str) -> bool {
    !text.contains(NON_PARAGRAPH) && !text.starts_with([' ', '\t'])
}

/// Incremental equivalent of markdown_parts for input with no fenced blocks or CRLF.
/// Complete lines are fed through the same budgets as a fresh split. The source stays
/// in the timeline, so a long physical line is resumed at its last grapheme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownStream {
    short_weight: Option<usize>,
    simple: bool,
    complete_parts: usize,
    tail_parts: Vec<String>,
    line_start: usize,
    line_weight: usize,
    line_has_text: bool,
    sentences: Option<SentenceSplit>,
    lines: TextBlock,
}

impl Default for MarkdownStream {
    fn default() -> Self {
        Self {
            short_weight: Some(0),
            simple: true,
            complete_parts: 0,
            tail_parts: Vec::new(),
            line_start: 0,
            line_weight: 0,
            line_has_text: false,
            sentences: None,
            lines: TextBlock::default(),
        }
    }
}

impl MarkdownStream {
    /// Append after an unchanged prefix. Return the first part whose contents changed.
    pub fn append(&mut self, parts: &mut Vec<String>, source: &str, from: usize) -> usize {
        let delta = &source[from..];
        let simple = self.simple
            && !delta.contains(NON_PARAGRAPH)
            && (from != 0 || !delta.starts_with([' ', '\t']));
        if let Some(weight) = self.short_weight {
            let weight = weight + eighths(delta);
            if weight <= BUDGET {
                self.short_weight = Some(weight);
                self.simple = simple;
                if let Some(part) = parts.first_mut() {
                    part.push_str(delta);
                } else {
                    parts.push(delta.to_owned());
                }
                return 0;
            }
        }

        // The first newline or Markdown marker can switch a long reply from a
        // standalone paragraph to blocks. That transition happens at most once.
        let from = if self.short_weight.is_some() || self.simple != simple {
            *self = Self::default();
            0
        } else {
            from
        };
        self.short_weight = None;
        self.simple = simple;

        let start = self.complete_parts;
        let mut tail = std::mem::take(&mut self.tail_parts);
        let mut end = from;
        for line in source[from..].split_inclusive('\n') {
            let content = line.strip_suffix('\n').unwrap_or(line);
            let complete = content.len() != line.len();
            self.push_line(&mut tail, source, content, end + content.len(), complete);
            end += line.len();
        }
        self.complete_parts += tail.len();
        self.preview(&mut tail, &source[self.line_start..]);

        let unchanged = tail
            .iter()
            .zip(&parts[start..])
            .take_while(|(now, before)| now == before)
            .count();
        let changed = start + unchanged;
        parts.truncate(changed);
        parts.extend(tail.drain(..).skip(unchanged));
        self.tail_parts = tail;
        changed
    }

    fn push_line(
        &mut self,
        parts: &mut Vec<String>,
        source: &str,
        delta: &str,
        end: usize,
        complete: bool,
    ) {
        self.line_weight += eighths(delta);
        self.line_has_text |= !delta.trim().is_empty();
        let mut added = delta;
        if self.sentences.is_none()
            && self.line_weight > BUDGET
            && (self.simple || self.line_has_text)
        {
            added = &source[self.line_start..end];
            self.sentences = Some(SentenceSplit::default());
            if !self.simple {
                self.lines.begin_line(parts, added);
                self.lines.flush(parts);
            }
        }
        if let Some(sentences) = &mut self.sentences {
            sentences.append(added, BUDGET, |piece| {
                if self.simple {
                    parts.push(piece);
                } else {
                    self.lines.pack(parts, piece);
                }
            });
        }
        if complete {
            if let Some(sentences) = self.sentences.take() {
                sentences.finish(BUDGET, |piece| self.lines.pack(parts, piece));
            } else {
                self.lines.add_line(
                    parts,
                    &source[self.line_start..end],
                    self.line_weight,
                    self.line_has_text,
                );
            }
            self.line_start = end + 1;
            self.line_weight = 0;
            self.line_has_text = false;
        }
    }

    fn preview(&self, parts: &mut Vec<String>, line: &str) {
        if self.simple && let Some(sentences) = &self.sentences {
            sentences.clone().finish(BUDGET, |piece| parts.push(piece));
            return;
        }

        let mut lines = self.lines.clone();
        if let Some(sentences) = &self.sentences {
            sentences
                .clone()
                .finish(BUDGET, |piece| lines.pack(parts, piece));
        } else if !line.is_empty() {
            lines.add_line(parts, line, self.line_weight, self.line_has_text);
        }
        lines.flush(parts);
        if !lines.rows.part.is_empty() || self.complete_parts == 0 {
            lines.rows.finish(parts);
        }
    }
}

// The mutable line piece and the packed row immediately before it. Blank lines
// wait for the next line, since indentation may continue the preceding block.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TextBlock {
    rows: Packer,
    piece: String,
    weight: usize,
    continuation: bool,
    blank: bool,
}

impl Default for TextBlock {
    fn default() -> Self {
        Self {
            rows: Packer::new("\n\n"),
            piece: String::new(),
            weight: 0,
            continuation: false,
            blank: false,
        }
    }
}

impl TextBlock {
    fn begin_line(&mut self, parts: &mut Vec<String>, line: &str) {
        if std::mem::take(&mut self.blank) {
            if indented(line) {
                self.join_line(parts, "", 0);
            } else {
                self.flush(parts);
                self.continuation = false;
            }
        }
    }

    fn add_line(&mut self, parts: &mut Vec<String>, line: &str, weight: usize, has_text: bool) {
        if has_text {
            self.begin_line(parts, line);
            self.join_line(parts, line, weight);
        } else {
            self.blank = true;
        }
    }

    fn join_line(&mut self, parts: &mut Vec<String>, line: &str, weight: usize) {
        if !self.piece.is_empty() && self.weight + weight + BREAK > BUDGET {
            self.flush(parts);
        }
        if !self.piece.is_empty() {
            self.piece.push('\n');
            self.weight += BREAK;
        }
        self.piece.push_str(line);
        self.weight += weight;
    }

    fn flush(&mut self, parts: &mut Vec<String>) {
        if !self.piece.is_empty() {
            self.weight = 0;
            let piece = std::mem::take(&mut self.piece);
            self.pack(parts, piece);
        }
    }

    fn pack(&mut self, parts: &mut Vec<String>, mut piece: String) {
        if self.continuation && indented(&piece) {
            piece.drain(..piece.len() - piece.trim_start().len());
        }
        self.rows.add(parts, piece);
        self.continuation = true;
    }
}

/// Plain text, as a user message or a tool's output reads, in parts that are each drawn as a
/// row: cut between lines, then after sentences, then inside a sentence.
pub fn plain_parts(text: &str) -> Vec<String> {
    if eighths(text) <= BUDGET {
        return vec![text.to_owned()];
    }
    let lines: Vec<&str> = text.lines().collect();
    let mut parts = Vec::new();
    let mut packer = Packer::new("\n");
    for piece in line_pieces(&lines, "\n") {
        packer.add(&mut parts, piece);
    }
    // A part of blank lines alone would draw as an empty block.
    packer.finish(&mut parts);
    parts.retain(|part| !part.trim().is_empty());
    parts
}

/// About how many columns of [`one_line`] fit in `width` layout units of text at `font_pt`
/// points: an ASCII letter of the app's fonts is a little over half an em wide.
pub fn columns(width: f64, font_pt: f64) -> usize {
    let column = font_pt * 4.0 / 3.0 * 0.56;
    (width.max(0.0) / column).floor() as usize
}

/// Text as one line: runs of white space and line breaks read as one space. The label that shows
/// it cuts it where its room ends; past [`FLAT_LIMIT`] characters no phone has room.
pub fn flat(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(FLAT_LIMIT * 3));
    let mut count = 0;
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        for ch in word.chars() {
            if count == FLAT_LIMIT {
                return out;
            }
            out.push(ch);
            count += 1;
        }
    }
    out
}

const FLAT_LIMIT: usize = 160;

/// The start of `text`, at most `columns` of it (a Chinese character counts two), ending in "…"
/// when there was more. Line breaks stay.
pub fn cut(text: &str, columns: usize) -> String {
    let mut used = 0;
    for (at, ch) in text.char_indices() {
        used += if ch.is_ascii() { 1 } else { 2 };
        if used > columns {
            return format!("{}…", text[..at].trim_end());
        }
    }
    text.to_owned()
}

/// How large a file is, counted like the computer's own file manager does.
pub fn file_size(bytes: u64) -> String {
    const UNITS: [&str; 3] = ["KB", "MB", "GB"];
    if bytes < 1024 {
        return arco_mobile_core::trf!("{bytes} 字节", "{bytes} bytes");
    }
    let mut size = bytes as f64 / 1024.0;
    let mut unit = 0;
    while size >= 1000.0 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    if size < 10.0 {
        format!("{size:.1} {}", UNITS[unit])
    } else {
        format!("{size:.0} {}", UNITS[unit])
    }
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
#[derive(Debug, Clone, PartialEq, Eq)]
struct Packer {
    joint: &'static str,
    part: String,
    weight: usize,
}

impl Packer {
    fn new(joint: &'static str) -> Self {
        Self {
            joint,
            part: String::new(),
            weight: 0,
        }
    }

    fn add(&mut self, parts: &mut Vec<String>, piece: String) {
        let weight = eighths(&piece);
        if !self.part.is_empty() && self.weight + eighths(self.joint) + weight > BUDGET {
            parts.push(std::mem::take(&mut self.part));
            self.weight = 0;
        }
        if !self.part.is_empty() {
            self.part.push_str(self.joint);
            self.weight += eighths(self.joint);
        }
        self.part.push_str(&piece);
        self.weight += weight;
    }

    fn finish(self, parts: &mut Vec<String>) {
        if !self.part.is_empty() || parts.is_empty() {
            parts.push(self.part);
        }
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
    let mut out = Vec::new();
    let mut split = SentenceSplit::default();
    split.append(line, limit, |piece| out.push(piece));
    split.finish(limit, |piece| out.push(piece));
    out
}

/// Keeps the last grapheme and the last cut available. An append may extend
/// the grapheme, or add a space that fits on the preceding row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct SentenceSplit {
    grapheme: String,
    piece: String,
    weight: usize,
    previous: Option<String>,
    previous_weight: usize,
}

impl SentenceSplit {
    fn append(&mut self, delta: &str, limit: usize, mut emit: impl FnMut(String)) {
        if delta.is_empty() {
            return;
        }
        let mut suffix = std::mem::take(&mut self.grapheme);
        suffix.push_str(delta);
        let mut graphemes = suffix.grapheme_indices(true).peekable();
        while let Some((at, grapheme)) = graphemes.next() {
            let Some((_, next)) = graphemes.peek() else {
                suffix.drain(..at);
                break;
            };
            self.push(grapheme, next.starts_with(no_break_before), limit, &mut emit);
        }
        self.grapheme = suffix;
    }

    fn finish(mut self, limit: usize, mut emit: impl FnMut(String)) {
        let last = std::mem::take(&mut self.grapheme);
        if !last.is_empty() {
            self.push(&last, false, limit, &mut emit);
        }
        if let Some(previous) = self.previous {
            emit(previous);
        }
        if !self.piece.is_empty() {
            emit(self.piece);
        }
    }

    fn cut(&mut self, emit: &mut impl FnMut(String)) {
        let current = std::mem::take(&mut self.piece);
        if let Some(previous) = self.previous.replace(current) {
            emit(previous);
        }
        self.previous_weight = std::mem::take(&mut self.weight);
    }

    fn push(
        &mut self,
        grapheme: &str,
        closing_next: bool,
        limit: usize,
        emit: &mut impl FnMut(String),
    ) {
        const ENDS: &[char] = &['。', '！', '？', '；', '…', '.', '!', '?', ';'];
        let width = eighths(grapheme);
        // A space after a cut stays at the end of the previous row where it is hidden.
        if self.piece.is_empty()
            && grapheme == " "
            && self.previous_weight + width <= limit
            && let Some(previous) = &mut self.previous
        {
            previous.push(' ');
            self.previous_weight += width;
            return;
        }
        if self.weight + width > limit {
            let mut carried = String::new();
            // Carry text into the next piece so closing marks do not start a row.
            if grapheme.starts_with(no_break_before) {
                while let Some((at, last)) = self.piece.grapheme_indices(true).next_back() {
                    if at == 0 || eighths(&carried) + eighths(last) + width > limit {
                        break;
                    }
                    let last = self.piece.split_off(at);
                    carried.insert_str(0, &last);
                    if !last.starts_with(no_break_before) {
                        break;
                    }
                }
                if carried.starts_with(no_break_before) {
                    self.piece.push_str(&carried);
                    carried.clear();
                }
            }
            let carried_weight = eighths(&carried);
            self.weight -= carried_weight;
            self.cut(emit);
            self.piece = carried;
            self.weight = carried_weight;
        }
        self.piece.push_str(grapheme);
        self.weight += width;
        if grapheme.starts_with(ENDS) && self.weight * 4 >= limit * 3 && !closing_next {
            self.cut(emit);
        } else if let Some(previous) = self.previous.take() {
            // Once this piece has content, a space can no longer change the earlier cut.
            emit(previous);
        }
    }
}

/// Columns `text` takes up: a wide character counts two, as in [`one_line`].
pub fn columns_of(text: &str) -> usize {
    text.trim()
        .chars()
        .map(|ch| if ch.is_ascii() { 1 } else { 2 })
        .sum()
}

/// The width of one column of `font_pt` text, as [`columns`] measures it.
pub fn column_width(font_pt: f64) -> f64 {
    font_pt * 4.0 / 3.0 * 0.56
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
    fn file_sizes_read_like_in_a_file_manager() {
        for (bytes, text) in [
            (0, "0 字节"),
            (1023, "1023 字节"),
            (1536, "1.5 KB"),
            (300 * 1024, "300 KB"),
            (5_201_440, "5.0 MB"),
            (200 << 20, "200 MB"),
        ] {
            assert_eq!(file_size(bytes), text);
        }
    }

    #[test]
    fn incremental_cuts_match_a_complete_paragraph() {
        let mut text = String::new();
        let mut parts = Vec::new();
        let mut stream = MarkdownStream::default();
        for delta in ["a", &chinese(150), "。", &chinese(42), "b", &chinese(500), "!", "c"] {
            let from = text.len();
            text.push_str(delta);
            stream.append(&mut parts, &text, from);
            assert_eq!(parts, markdown_parts(&text));
        }
        let fence = format!("```{}\nx\n```", chinese(800));
        assert!(markdown_parts(&fence).iter().all(|part| weight(part) <= PART_WEIGHT));
    }

    #[test]
    fn streaming_parts_match_fresh_splits_at_line_and_grapheme_boundaries() {
        let cjk = chinese(191);
        let long = format!("{cjk}1");
        let word = "abc。".repeat(120);
        let spaces = " ".repeat(500);
        let tokens = [
            long.as_str(),
            "\u{FE0F}",
            "\u{20E3}",
            "📱",
            "\u{200D}",
            "🎉",
            "🇨",
            "🇳",
            "。」「，",
            "#",
            "\n",
            "\n\n\t",
            "  ",
            spaces.as_str(),
            "",
            "a",
            "- ",
            "2. 又一项 ",
            "   - 子项",
            word.as_str(),
        ];
        let mut seed = 41u32;
        for mut source in [String::new(), "全角空白".repeat(160), "\u{3000}".repeat(750)] {
            let mut stream = MarkdownStream::default();
            let mut parts = Vec::new();
            stream.append(&mut parts, &source, 0);
            for _ in 0..55 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let delta = tokens[(seed >> 16) as usize % tokens.len()];
                let from = source.len();
                source.push_str(delta);
                let changed = stream.append(&mut parts, &source, from);
                assert_eq!(parts, markdown_parts(&source), "append {delta:?} at {from}");
                assert!(parts.len().saturating_sub(changed) <= 6 || delta == "#");
            }
        }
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
