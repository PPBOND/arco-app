use {
    super::{
        color::Color,
        font::{Font, FontId, GlyphId},
        font_family::{FontFamily, FontFamilyId},
        geom::{Point, Rect, Size},
        loader::{self, FontDefinition, FontFamilyDefinition, Loader},
        num::Zero,
        rasterizer::{self, RasterizedGlyph, Rasterizer},
        sdfer,
        selection::{Cursor, CursorPosition, Selection},
        shaper::{self, ShapedText},
        substr::Substr,
    },
    std::{
        borrow::Borrow,
        cell::RefCell,
        collections::{HashMap, VecDeque},
        hash::{Hash, Hasher},
        mem,
        rc::Rc,
    },
    unicode_segmentation::UnicodeSegmentation,
};

const LPXS_PER_INCH: f32 = 96.0;
const PTS_PER_INCH: f32 = 72.0;

#[derive(Debug)]
pub struct Layouter {
    loader: Loader,
    cache_size: usize,
    cached_params: VecDeque<OwnedLayoutParams>,
    cached_results: HashMap<OwnedLayoutParams, Rc<LaidoutText>>,
}

impl Layouter {
    pub fn new(settings: Settings) -> Self {
        Self {
            loader: Loader::new(settings.loader),
            cache_size: settings.cache_size,
            cached_params: VecDeque::with_capacity(settings.cache_size),
            cached_results: HashMap::with_capacity(settings.cache_size),
        }
    }

    pub fn rasterizer(&self) -> &Rc<RefCell<Rasterizer>> {
        self.loader.rasterizer()
    }

    pub fn is_font_family_known(&self, id: FontFamilyId) -> bool {
        self.loader.is_font_family_known(id)
    }

    pub fn is_font_known(&self, id: FontId) -> bool {
        self.loader.is_font_known(id)
    }

    pub fn define_font_family(&mut self, id: FontFamilyId, definition: FontFamilyDefinition) {
        self.loader.define_font_family(id, definition);
    }

    pub fn define_font(&mut self, id: FontId, definition: FontDefinition) {
        self.loader.define_font(id, definition);
    }

    pub fn get_or_layout(&mut self, params: impl LayoutParams) -> Rc<LaidoutText> {
        if let Some(result) = self.cached_results.get(&params as &dyn LayoutParams) {
            return result.clone();
        }
        if self.cached_params.len() == self.cache_size {
            let params = self.cached_params.pop_front().unwrap();
            self.cached_results.remove(&params);
        }
        let params = params.to_owned();
        let result = Rc::new(self.layout(params.clone()));
        self.cached_params.push_back(params.clone());
        self.cached_results.insert(params, result.clone());
        result
    }

    fn layout(&mut self, params: OwnedLayoutParams) -> LaidoutText {
        let font_family = self
            .loader
            .get_or_load_font_family(params.style.font_family_id)
            .clone();
        LayoutContext::new(font_family, params.text, params.style, params.options).layout_multiline()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub loader: loader::Settings,
    pub cache_size: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            loader: loader::Settings {
                shaper: shaper::Settings { cache_size: 4096 },
                rasterizer: rasterizer::Settings {
                    sdfer: sdfer::Settings {
                        padding: 4,
                        radius: 8.0,
                        cutoff: 0.25,
                    },
                    grayscale_atlas_size: Size::new(4096, 4096),
                    color_atlas_size: Size::new(2048, 2048),
                },
            },
            cache_size: 4096,
        }
    }
}

/// The ellipsis of a cut row. The fonts of the interface draw it on the baseline at this private
/// code point (see `fonts.py`): the one at U+2026 is Chinese punctuation, set in the middle.
const ELLIPSIS: &str = "\u{E000}";

#[derive(Debug)]
struct LayoutContext {
    font_family: Rc<FontFamily>,
    text: Substr,
    style: Style,
    options: LayoutOptions,
    current_point_in_lpxs: Point<f32>,
    current_row_start: usize,
    current_row_end: usize,
    rows: Vec<LaidoutRow>,
    glyphs: Vec<LaidoutGlyph>,
}

impl LayoutContext {
    fn new(font_family: Rc<FontFamily>, text: Substr, style: Style, options: LayoutOptions) -> Self {
        Self {
            font_family,
            text,
            style,
            options,
            current_point_in_lpxs: Point::new(options.first_row_indent_in_lpxs, 0.0),
            current_row_start: 0,
            current_row_end: 0,
            rows: Vec::new(),
            glyphs: Vec::new(),
        }
    }

    fn current_row_is_first(&self) -> bool {
        self.rows.is_empty()
    }

    fn current_row_is_continuation(&self) -> bool {
        self.current_row_is_first() && self.options.first_row_indent_in_lpxs > 0.0
    }

    fn current_row_is_empty(&self) -> bool {
        self.current_row_start == self.current_row_end
    }

    fn current_row_len(&self) -> usize {
        self.current_row_end - self.current_row_start
    }

    fn span_text(&self, len: usize) -> Substr {
        self.text
            .substr(self.current_row_end..self.current_row_end + len)
    }

    fn remaining_width_in_lpxs(&self) -> Option<f32> {
        if self.options.wrap {
            self.options
                .max_width_in_lpxs
                .map(|max_width_in_lpxs| max_width_in_lpxs - self.current_point_in_lpxs.x)
        } else {
            None
        }
    }

    fn layout_multiline(mut self) -> LaidoutText {
        for (line_index, len) in self
            .text
            .clone()
            .split('\n')
            .map(|line| line.len())
            .enumerate()
        {
            if line_index != 0 {
                self.finish_current_row(true);
            }
            self.layout(len);
        }
        self.finish_current_row(false);
        self.finish()
    }

    fn layout(&mut self, len: usize) {
        if self.remaining_width_in_lpxs().is_none() {
            self.layout_directly(len);
        } else {
            self.layout_by_word(len);
        }
    }

    fn layout_by_word(&mut self, len: usize) {
        let mut fitter = Fitter::new(
            self.span_text(len),
            self.font_family.clone(),
            self.style.font_size_in_lpxs(),
            SegmentKind::Word,
        );
        while !fitter.is_empty() {
            match fitter.fit(self.remaining_width_in_lpxs().unwrap()) {
                Some(text) => {
                    self.append_text(&text)
                },
                None => {
                    let next_word = &self.text[self.current_row_end..][..fitter.next_len()];
                    if next_word.chars().all(|char| char.is_whitespace()) {
                        self.layout_directly(fitter.pop_next_len());
                    } else if self.current_row_is_empty() && !self.current_row_is_continuation() {
                        self.layout_by_grapheme(fitter.pop_next_len());
                    } else {
                        self.finish_current_row(false);
                    }
                }
            }
        }
    }

    fn layout_by_grapheme(&mut self, len: usize) {
        self.layout_by_segments(len, SegmentKind::Grapheme);
    }

    fn layout_by_segments(&mut self, len: usize, kind: SegmentKind) {
        let mut fitter = Fitter::new(
            self.span_text(len),
            self.font_family.clone(),
            self.style.font_size_in_lpxs(),
            kind,
        );
        while !fitter.is_empty() {
            match fitter.fit(self.remaining_width_in_lpxs().unwrap()) {
                Some(text) => self.append_text(&text),
                None => {
                    if self.current_row_is_empty() {
                        let len = fitter.pop_next_len();
                        let glued = &self.text[self.current_row_end..][..len];
                        // Closing marks glued to a grapheme that no row holds are broken
                        // between their graphemes after all, rather than drawn past the edge.
                        if kind == SegmentKind::Grapheme && glued.graphemes(true).nth(1).is_some() {
                            self.layout_by_segments(len, SegmentKind::PlainGrapheme);
                        } else {
                            self.layout_directly(len);
                        }
                    } else {
                        self.finish_current_row(false);
                    }
                }
            }
        }
    }

    fn layout_directly(&mut self, len: usize) {
        self.append_text(
            &self.font_family.get_or_shape(
                self.text
                    .substr(self.current_row_end..self.current_row_end + len),
            ),
        );
    }

    fn append_text(&mut self, text: &ShapedText) {
       for glyph in &text.glyphs {
            let mut glyph = LaidoutGlyph {
                origin_in_lpxs: Point::ZERO,
                font: glyph.font.clone(),
                font_size_in_lpxs: self.style.font_size_in_lpxs(),
                color: self.style.color,
                id: glyph.id,
                cluster: self.current_row_len() + glyph.cluster,
                advance_in_ems: glyph.advance_in_ems,
                offset_in_ems: glyph.offset_in_ems,
            };
            glyph.origin_in_lpxs.x = self.current_point_in_lpxs.x;
            self.current_point_in_lpxs.x += glyph.advance_in_lpxs();
            self.glyphs.push(glyph);
        }
        self.current_row_end += text.text.len();
    }

    fn finish_current_row(&mut self, newline: bool) {
        let font = self.font_family.fonts().get(0);
        let font_size_in_lpxs = self.style.font_size_in_lpxs();
        let ascender_in_lpxs =
            font.map_or(0.0, |font| font.ascender_in_ems()) * font_size_in_lpxs;
        let descender_in_lpxs =
            font.map_or(0.0, |font| font.descender_in_ems()) * font_size_in_lpxs;
        let line_gap_in_lpxs =
            font.map_or(0.0, |font| font.line_gap_in_ems()) * font_size_in_lpxs;

        let text = self
            .text
            .substr(self.current_row_start..self.current_row_end);
        let width_in_lpxs = self.current_point_in_lpxs.x;

        let mut glyphs = mem::take(&mut self.glyphs);
        let width_in_lpxs = self.cut_row(&mut glyphs, width_in_lpxs);
        let mut row = LaidoutRow {
            origin_in_lpxs: Point::ZERO,
            text,
            newline,
            width_in_lpxs,
            ascender_in_lpxs,
            descender_in_lpxs,
            line_gap_in_lpxs,
            line_spacing_scale: self.options.line_spacing_scale,
            glyphs,
        };

        self.current_point_in_lpxs.x = 0.0;
        self.current_point_in_lpxs.y += self.rows.last().map_or(row.ascender_in_lpxs, |prev_row| {
            prev_row.line_spacing_in_lpxs(&row)
        });
        let max_width_in_lpxs = self.options.max_width_in_lpxs.unwrap_or(row.width_in_lpxs);
        let remaining_width_in_lpxs = max_width_in_lpxs - row.width_in_lpxs;
        row.origin_in_lpxs.x = self.options.align * remaining_width_in_lpxs;
        row.origin_in_lpxs.y = self.current_point_in_lpxs.y;
        self.current_row_start = self.current_row_end;
        if newline {
            self.current_row_start += 1;
            self.current_row_end += 1;
        }
        self.rows.push(row);
    }

    /// Arco Mobile: cuts a row that is not allowed to wrap where its room ends, and ends it in an
    /// ellipsis. Returns the width of what is left. The row keeps its whole text.
    fn cut_row(&self, glyphs: &mut Vec<LaidoutGlyph>, width_in_lpxs: f32) -> f32 {
        let Some(room) = self.options.max_width_in_lpxs else {
            return width_in_lpxs;
        };
        // Half a unit is within the rounding of a layout that fits exactly.
        if !self.options.ellipsis || self.options.wrap || width_in_lpxs <= room + 0.5 {
            return width_in_lpxs;
        }
        let ellipsis = self.font_family.get_or_shape(ELLIPSIS.into());
        let font_size_in_lpxs = self.style.font_size_in_lpxs();
        let ellipsis_in_lpxs: f32 = ellipsis
            .glyphs
            .iter()
            .map(|glyph| glyph.advance_in_ems * font_size_in_lpxs)
            .sum();
        while let Some(last) = glyphs.last() {
            // Glyphs of one cluster draw one character, such as an accent on its letter.
            let cluster = last.cluster;
            let end = last.origin_in_lpxs.x + last.advance_in_lpxs();
            let blank = self.text[self.current_row_start + cluster..]
                .starts_with(char::is_whitespace);
            if end + ellipsis_in_lpxs <= room && !blank {
                break;
            }
            while glyphs.last().is_some_and(|glyph| glyph.cluster == cluster) {
                glyphs.pop();
            }
        }
        let mut x = glyphs
            .last()
            .map_or(0.0, |last| last.origin_in_lpxs.x + last.advance_in_lpxs());
        for glyph in &ellipsis.glyphs {
            let glyph = LaidoutGlyph {
                origin_in_lpxs: Point::new(x, 0.0),
                font: glyph.font.clone(),
                font_size_in_lpxs,
                color: self.style.color,
                id: glyph.id,
                cluster: self.current_row_len(),
                advance_in_ems: glyph.advance_in_ems,
                offset_in_ems: glyph.offset_in_ems,
            };
            x += glyph.advance_in_lpxs();
            glyphs.push(glyph);
        }
        x
    }

    fn finish(self) -> LaidoutText {
        LaidoutText {
            text: self.text,
            size_in_lpxs: Size::new(
                self.rows
                    .iter()
                    .map(|row| row.width_in_lpxs)
                    .reduce(f32::max)
                    .unwrap_or(0.0),
                self.current_point_in_lpxs.y - self.rows.last().unwrap().descender_in_lpxs,
            ),
            rows: self.rows,
        }
    }
}

/// Arco Mobile: the lengths of the segments a line may break between. Word bounds split every
/// CJK character and every punctuation mark apart, so on their own they let a line start with
/// "，" or end with "（". A segment that starts with closing punctuation joins the one before
/// it, and the segment after opening punctuation joins that one, as CJK line breaking requires.
fn word_lens(text: &str) -> Vec<usize> {
    let mut lens: Vec<usize> = Vec::new();
    let mut glue_next = false;
    for segment in text.split_word_bounds() {
        let glue = glue_next || segment.chars().next().is_some_and(no_break_before);
        match lens.last_mut() {
            Some(last) if glue => *last += segment.len(),
            _ => lens.push(segment.len()),
        }
        glue_next = segment.chars().next_back().is_some_and(no_break_after);
    }
    lens
}

/// The text's graphemes, glued like [`word_lens`]: a word too wide for a line is cut between
/// its graphemes, and its closing mark still never starts the next line.
fn grapheme_lens(text: &str) -> Vec<usize> {
    let mut lens: Vec<usize> = Vec::new();
    let mut glue_next = false;
    for segment in text.graphemes(true) {
        let glue = glue_next || segment.chars().next().is_some_and(no_break_before);
        match lens.last_mut() {
            Some(last) if glue => *last += segment.len(),
            _ => lens.push(segment.len()),
        }
        glue_next = segment.chars().next_back().is_some_and(no_break_after);
    }
    lens
}

/// Punctuation that closes or ends something: a line never starts with it.
fn no_break_before(ch: char) -> bool {
    matches!(
        ch,
        '，' | '。' | '、' | '；' | '：' | '！' | '？' | '）' | '」' | '』' | '】' | '》' | '〉'
            | '〕' | '］' | '｝' | '〗' | '〙' | '〛' | '”' | '’' | '…' | '‥' | '・' | '·'
            | '％' | '．' | ',' | '.' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '%'
    )
}

/// Punctuation that opens something: a line never ends with it.
fn no_break_after(ch: char) -> bool {
    matches!(
        ch,
        '（' | '「' | '『' | '【' | '《' | '〈' | '〔' | '［' | '｛' | '〖' | '〘' | '〚' | '“'
            | '‘' | '(' | '[' | '{'
    )
}

#[derive(Debug)]
struct Fitter {
    text: Substr,
    font_family: Rc<FontFamily>,
    font_size_in_lpxs: f32,
    lens: Vec<usize>,
    widths_in_lpxs: Option<Vec<f32>>,
}

impl Fitter {
    fn new(
        text: Substr,
        font_family: Rc<FontFamily>,
        font_size_in_lpxs: f32,
        segment_kind: SegmentKind,
    ) -> Self {
        let lens: Vec<_> = match segment_kind {
            SegmentKind::Word => word_lens(&text),
            SegmentKind::Grapheme => grapheme_lens(&text),
            SegmentKind::PlainGrapheme => text.graphemes(true).map(|segment| segment.len()).collect(),
        };
        Self {
            text,
            font_family,
            font_size_in_lpxs,
            lens,
            widths_in_lpxs: None,
        }
    }

    fn measure_segments(&mut self) -> &[f32] {
        self.widths_in_lpxs.get_or_insert_with(|| {
            self.lens
                .iter()
                .copied()
                .scan(0, |start, len| {
                    let end = *start + len;
                    let segment = self.font_family.get_or_shape(self.text.substr(*start..end));
                    *start = end;
                    Some(segment.width_in_ems * self.font_size_in_lpxs)
                })
                .collect()
        })
    }

    fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    fn next_len(&self) -> usize {
        self.lens[0]
    }

    fn fit(&mut self, wrap_width_in_lpxs: f32) -> Option<Rc<ShapedText>> {
        if let Some(text) = self.fit_remaining(wrap_width_in_lpxs) {
            self.consume(self.lens.len(), text.text.len());
            return Some(text);
        }
        self.fit_prefix(wrap_width_in_lpxs)
    }

    fn fit_remaining(&mut self, wrap_width_in_lpxs: f32) -> Option<Rc<ShapedText>> {
        let font_size = self.font_size_in_lpxs;
        if self.lens.len() < 2
            || !font_size.is_finite()
            || font_size <= 0.0
            || !wrap_width_in_lpxs.is_finite()
            || self.text.len() as f32 > 4.0 * (wrap_width_in_lpxs / font_size)
        {
            return None;
        }

        // If every probe succeeds, the original search goes right from this
        // midpoint. At stable boundaries its shaped prefixes are slices of the
        // whole run, so nonnegative advances bound their widths by the full width.
        let first_probe_count = (self.lens.len() + 2) / 2;
        let first_probe_len: usize = self.lens[..first_probe_count].iter().sum();
        let text = self.font_family.get_or_shape(self.text.clone());
        if text.width_in_ems * font_size > wrap_width_in_lpxs
            || first_probe_len <= text.last_unstable_prefix_break
            || !text.glyphs.iter().all(|glyph| glyph.advance_in_ems >= 0.0)
        {
            return None;
        }

        // Preserve the old rejection based on separately shaped segments.
        // Basic Han characters use the same script in every font pass. With
        // one glyph per segment and all breaks safe, their advances are exact.
        let estimated_width: f32 = if text.last_unstable_prefix_break == 0
            && text.glyphs.len() == self.lens.len()
            && self.text.chars().all(shaper::is_basic_han)
        {
            text.glyphs
                .iter()
                .map(|glyph| glyph.advance_in_ems * font_size)
                .sum()
        } else {
            self.measure_segments()
                .iter()
                .try_fold(0.0, |sum, &width| (width >= 0.0).then_some(sum + width))?
        };
        (0.5 * estimated_width <= wrap_width_in_lpxs).then_some(text)
    }

    fn fit_prefix(&mut self, wrap_width_in_lpxs: f32) -> Option<Rc<ShapedText>> {
        self.measure_segments();

        let mut min_count = 1;
        let mut max_count = self.lens.len() + 1;
        let mut best_fit = None;
        while min_count < max_count {
            let mid_count = (min_count + max_count) / 2;
            if let Some(text) = self.shape_if_fits(mid_count, wrap_width_in_lpxs) {
                best_fit = Some((mid_count, text));
                min_count = mid_count + 1;
            } else {
                max_count = mid_count;
            }
        }
        let (count, text) = best_fit?;
        self.consume(count, text.text.len());
        Some(text)
    }

    fn shape_if_fits(&self, count: usize, wrap_width_in_lpxs: f32) -> Option<Rc<ShapedText>> {
        let estimated_width_in_lpxs: f32 =
            self.widths_in_lpxs.as_ref().unwrap()[..count].iter().sum();
        if 0.5 * estimated_width_in_lpxs > wrap_width_in_lpxs {
            return None;
        }
        let len = self.lens[..count].iter().sum();
        let text = self.font_family.get_or_shape(self.text.substr(0..len));
        let actual_width_in_lpxs = text.width_in_ems * self.font_size_in_lpxs;
        if actual_width_in_lpxs > wrap_width_in_lpxs {
            return None;
        }
        Some(text)
    }

    fn consume(&mut self, count: usize, len: usize) {
        self.lens.drain(..count);
        if let Some(widths) = &mut self.widths_in_lpxs {
            widths.drain(..count);
        }
        self.text = self.text.substr(len..);
    }

    fn pop_next_len(&mut self) -> usize {
        let len = self.next_len();
        self.consume(1, len);
        len
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SegmentKind {
    Word,
    /// Graphemes with closing marks glued to the one before them (see `grapheme_lens`).
    Grapheme,
    /// Graphemes one by one.
    PlainGrapheme,
}

pub trait LayoutParams {
    fn to_owned(self) -> OwnedLayoutParams;
    fn text(&self) -> &str;
    fn style(&self) -> Style;
    fn options(&self) -> LayoutOptions;
}

impl Eq for dyn LayoutParams + '_ {}

impl Hash for dyn LayoutParams + '_ {
    fn hash<H>(&self, hasher: &mut H)
    where
        H: Hasher,
    {
        self.text().hash(hasher);
        self.style().hash(hasher);
        self.options().hash(hasher);
    }
}

impl PartialEq for dyn LayoutParams + '_ {
    fn eq(&self, other: &Self) -> bool {
        if self.text() != other.text() {
            return false;
        }
        if self.style() != other.style() {
            return false;
        }
        if self.options() != other.options() {
            return false;
        }
        true
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct OwnedLayoutParams {
    pub text: Substr,
    pub style: Style,
    pub options: LayoutOptions,
}

impl<'a> Borrow<dyn LayoutParams + 'a> for OwnedLayoutParams {
    fn borrow(&self) -> &(dyn LayoutParams + 'a) {
        self
    }
}

impl LayoutParams for OwnedLayoutParams {
    fn to_owned(self) -> Self {
        self
    }

    fn text(&self) -> &str {
        &self.text
    }

    fn style(&self) -> Style {
        self.style
    }

    fn options(&self) -> LayoutOptions {
        self.options
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BorrowedLayoutParams<'a> {
    pub text: &'a str,
    pub style: Style,
    pub options: LayoutOptions,
}

impl<'a> Borrow<dyn LayoutParams + 'a> for BorrowedLayoutParams<'a> {
    fn borrow(&self) -> &(dyn LayoutParams + 'a) {
        self
    }
}

impl<'a> LayoutParams for BorrowedLayoutParams<'a> {
    fn to_owned(self) -> OwnedLayoutParams {
        OwnedLayoutParams {
            text: self.text.into(),
            style: self.style,
            options: self.options,
        }
    }

    fn text(&self) -> &str {
        self.text
    }

    fn style(&self) -> Style {
        self.style
    }

    fn options(&self) -> LayoutOptions {
        self.options
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub font_family_id: FontFamilyId,
    pub font_size_in_pts: f32,
    pub color: Option<Color>,
}

impl Style {
    fn font_size_in_lpxs(&self) -> f32 {
        self.font_size_in_pts * LPXS_PER_INCH / PTS_PER_INCH
    }
}

impl Eq for Style {}

impl Hash for Style {
    fn hash<H>(&self, hasher: &mut H)
    where
        H: Hasher,
    {
        self.font_family_id.hash(hasher);
        self.font_size_in_pts.to_bits().hash(hasher);
        self.color.hash(hasher);
    }
}

impl PartialEq for Style {
    fn eq(&self, other: &Self) -> bool {
        if self.font_family_id != other.font_family_id {
            return false;
        }
        if self.font_size_in_lpxs().to_bits() != other.font_size_in_lpxs().to_bits() {
            return false;
        }
        if self.color != other.color {
            return false;
        }
        true
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LayoutOptions {
    pub first_row_indent_in_lpxs: f32,
    // Note: currently does nothing. Only used by `TextFlow`. Should be removed once `TextFlow` is
    // replaced with `TextFlow2`.
    pub first_row_min_line_spacing_below_in_lpxs: f32,
    pub max_width_in_lpxs: Option<f32>,
    pub wrap: bool,
    /// Arco Mobile: a row that does not wrap ends in an ellipsis where its room ends.
    pub ellipsis: bool,
    pub align: f32,
    pub line_spacing_scale: f32,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        Self {
            first_row_indent_in_lpxs: 0.0,
            first_row_min_line_spacing_below_in_lpxs: 0.0,
            max_width_in_lpxs: None,
            wrap: false,
            ellipsis: false,
            align: 0.0,
            line_spacing_scale: 1.0,
        }
    }
}

impl Eq for LayoutOptions {}

impl Hash for LayoutOptions {
    fn hash<H>(&self, hasher: &mut H)
    where
        H: Hasher,
    {
        self.first_row_indent_in_lpxs.to_bits().hash(hasher);
        self.first_row_min_line_spacing_below_in_lpxs
            .to_bits()
            .hash(hasher);
        self.max_width_in_lpxs.map(f32::to_bits).hash(hasher);
        self.wrap.hash(hasher);
        self.ellipsis.hash(hasher);
        self.align.to_bits().hash(hasher);
        self.line_spacing_scale.to_bits().hash(hasher);
    }
}

impl PartialEq for LayoutOptions {
    fn eq(&self, other: &Self) -> bool {
        if self.first_row_indent_in_lpxs.to_bits() != other.first_row_indent_in_lpxs.to_bits() {
            return false;
        }
        if self.first_row_min_line_spacing_below_in_lpxs.to_bits()
            != other.first_row_min_line_spacing_below_in_lpxs.to_bits()
        {
            return false;
        }
        if self.max_width_in_lpxs.map(f32::to_bits) != other.max_width_in_lpxs.map(f32::to_bits) {
            return false;
        }
        if self.wrap != other.wrap || self.ellipsis != other.ellipsis {
            return false;
        }
        if self.align != other.align {
            return false;
        }
        true
    }
}

#[derive(Clone, Debug)]
pub struct LaidoutText {
    pub text: Substr,
    pub size_in_lpxs: Size<f32>,
    pub rows: Vec<LaidoutRow>,
}

impl LaidoutText {
    pub fn cursor_to_position(&self, cursor: Cursor) -> CursorPosition {
        let row_index = self.cursor_to_row_index(cursor);
        let row = &self.rows[row_index];
        let x_in_lpxs = row.index_to_x_in_lpxs(cursor.index - row.text.start_in_parent());
        CursorPosition {
            row_index,
            x_in_lpxs,
        }
    }

    fn cursor_to_row_index(&self, cursor: Cursor) -> usize {
        for (row_index, row) in self.rows.iter().enumerate() {
            if cursor.index < row.text.end_in_parent() {
                return row_index;
            }
            if cursor.index == row.text.end_in_parent() {
                if row.newline || !cursor.prefer_next_row {
                    return row_index;
                }
            }
        }
        self.rows.len() - 1
    }

    pub fn point_in_lpxs_to_cursor(&self, point_in_lpxs: Point<f32>) -> Cursor {
        let row_index = self.y_in_lpxs_to_row_index(point_in_lpxs.y);
        self.position_to_cursor(CursorPosition {
            row_index,
            x_in_lpxs: point_in_lpxs.x,
        })
    }

    fn y_in_lpxs_to_row_index(&self, y_in_lpxs: f32) -> usize {
        if y_in_lpxs < 0.0 {
            return 0;
        }
        for (row_index, row) in self.rows.iter().enumerate() {
            let line_spacing_in_lpxs = self
                .rows
                .get(row_index + 1)
                .map_or(0.0, |next_row| row.line_spacing_in_lpxs(next_row));
            if y_in_lpxs < row.origin_in_lpxs.y + 0.5 * line_spacing_in_lpxs {
                return row_index;
            }
        }
        self.rows.len() - 1
    }

    pub fn position_to_cursor(&self, position: CursorPosition) -> Cursor {
        let row = &self.rows[position.row_index];
        let index = row.x_in_lpxs_to_index(position.x_in_lpxs);
        Cursor {
            index: row.text.start_in_parent() + index,
            prefer_next_row: if index == 0 { true } else { false },
        }
    }

    pub fn selection_rects(&self, selection: Selection) -> Vec<SelectionRect> {
        let mut rects = Vec::new();
        self.for_each_selection_rect(selection, |r| rects.push(r));
        rects
    }

    // TextFlow consumes each rectangle immediately. Keep the owned result above
    // for callers that need it after the layout has been released.
    pub(crate) fn for_each_selection_rect(
        &self,
        selection: Selection,
        mut emit: impl FnMut(SelectionRect),
    ) {
        let CursorPosition {
            row_index: start_row_index,
            x_in_lpxs: start_x_in_lpxs,
        } = self.cursor_to_position(selection.start());
        let CursorPosition {
            row_index: end_row_index,
            x_in_lpxs: end_x_in_lpxs,
        } = self.cursor_to_position(selection.end());
        if start_row_index == end_row_index {
            let row = &self.rows[start_row_index];
            emit(SelectionRect {
                rect_in_lpxs: Rect::new(
                    Point::new(start_x_in_lpxs, row.origin_in_lpxs.y - row.ascender_in_lpxs),
                    Size::new(
                        end_x_in_lpxs - start_x_in_lpxs,
                        row.ascender_in_lpxs - row.descender_in_lpxs,
                    ),
                ),
                ascender_in_lpxs: row.ascender_in_lpxs,
            });
        } else {
            let start_row = &self.rows[start_row_index];
            let end_row = &self.rows[end_row_index];
            emit(SelectionRect {
                rect_in_lpxs: Rect::new(
                    Point::new(
                        start_x_in_lpxs,
                        start_row.origin_in_lpxs.y - start_row.ascender_in_lpxs,
                    ),
                    Size::new(
                        start_row.width_in_lpxs - start_x_in_lpxs,
                        start_row.ascender_in_lpxs - start_row.descender_in_lpxs,
                    ),
                ),
                ascender_in_lpxs: start_row.ascender_in_lpxs
            });
            for row_index in start_row_index + 1..end_row_index {
                let row = &self.rows[row_index];
                emit(SelectionRect {
                    rect_in_lpxs: Rect::new(
                        Point::new(
                            row.origin_in_lpxs.x,
                            row.origin_in_lpxs.y - row.ascender_in_lpxs,
                        ),
                        Size::new(
                            row.width_in_lpxs,
                            row.ascender_in_lpxs - row.descender_in_lpxs,
                        ),
                    ),
                    ascender_in_lpxs: row.ascender_in_lpxs
                });
            }
            emit(SelectionRect {
                rect_in_lpxs: Rect::new(
                    Point::new(0.0, end_row.origin_in_lpxs.y - end_row.ascender_in_lpxs),
                    Size::new(
                        end_x_in_lpxs,
                        end_row.ascender_in_lpxs - end_row.descender_in_lpxs,
                    ),
                ),
                ascender_in_lpxs: end_row.ascender_in_lpxs,
            });
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SelectionRect {
    pub rect_in_lpxs: Rect<f32>,
    pub ascender_in_lpxs: f32,
}

#[derive(Clone, Debug)]
pub struct LaidoutRow {
    pub origin_in_lpxs: Point<f32>,
    pub text: Substr,
    pub newline: bool,
    pub width_in_lpxs: f32,
    pub ascender_in_lpxs: f32,
    pub descender_in_lpxs: f32,
    pub line_gap_in_lpxs: f32,
    pub line_spacing_scale: f32,
    pub glyphs: Vec<LaidoutGlyph>,
}

impl LaidoutRow {
    pub fn line_spacing_in_lpxs(&self, next_row: &LaidoutRow) -> f32 {
        (self.line_gap_in_lpxs - self.descender_in_lpxs + next_row.ascender_in_lpxs) * next_row.line_spacing_scale
    }

    pub fn x_in_lpxs_to_index(&self, x_in_lpxs: f32) -> usize {
        use {super::slice::SliceExt, unicode_segmentation::UnicodeSegmentation};

        let mut glyph_groups = self
            .glyphs
            .group_by(|glyph_0, glyph_1| glyph_0.cluster == glyph_1.cluster)
            .peekable();
        while let Some(glyph_group) = glyph_groups.next() {
            let start = glyph_group[0].cluster;
            let start_x_in_lpxs = glyph_group[0].origin_in_lpxs.x;
            let next_glyph_group = glyph_groups.peek();
            let end = next_glyph_group.map_or(self.text.len(), |next_glyph_group| {
                next_glyph_group[0].cluster
            });
            let end_x_in_lpxs = next_glyph_group.map_or(self.width_in_lpxs, |next_glyph_group| {
                next_glyph_group[0].origin_in_lpxs.x
            });
            let width_in_lpxs = end_x_in_lpxs - start_x_in_lpxs;
            let grapheme_count = self.text[start..end].graphemes(true).count();
            let grapheme_width_in_lpxs = width_in_lpxs / grapheme_count as f32;
            let mut current_x_in_lpxs = start_x_in_lpxs;
            for (grapheme_start, _) in self.text[start..end].grapheme_indices(true) {
                if x_in_lpxs < current_x_in_lpxs + 0.5 * grapheme_width_in_lpxs {
                    return start + grapheme_start;
                }
                current_x_in_lpxs += grapheme_width_in_lpxs;
            }
        }
        self.text.len()
    }

    pub fn index_to_x_in_lpxs(&self, index: usize) -> f32 {
        // Whole-run decorations always ask for the end. No grapheme starts
        // there: the previous loop would traverse every cluster and return width.
        if index >= self.text.len() {
            return self.width_in_lpxs;
        }
        use {super::slice::SliceExt, unicode_segmentation::UnicodeSegmentation};

        let mut glyph_groups = self
            .glyphs
            .group_by(|glyph_0, glyph_1| glyph_0.cluster == glyph_1.cluster)
            .peekable();
        while let Some(glyph_group) = glyph_groups.next() {
            let start = glyph_group[0].cluster;
            let start_x_in_lpxs = glyph_group[0].origin_in_lpxs.x;
            let end = glyph_groups
                .peek()
                .map_or(self.text.len(), |next_glyph_group| {
                    next_glyph_group[0].cluster
                });
            let end_x_in_lpxs = glyph_groups
                .peek()
                .map_or(self.width_in_lpxs, |next_glyph_group| {
                    next_glyph_group[0].origin_in_lpxs.x
                });
            let width_in_lpxs = end_x_in_lpxs - start_x_in_lpxs;
            let grapheme_count = self.text[start..end].graphemes(true).count();
            let grapheme_width_in_lpxs = width_in_lpxs / grapheme_count as f32;
            let mut current_x_in_lpxs = start_x_in_lpxs;
            for (grapheme_start, _) in self.text[start..end].grapheme_indices(true) {
                let grapheme_start = start + grapheme_start;
                if index == grapheme_start {
                    return current_x_in_lpxs;
                }
                current_x_in_lpxs += grapheme_width_in_lpxs;
            }
        }
        self.width_in_lpxs
    }
}

#[derive(Clone, Debug)]
pub struct LaidoutGlyph {
    pub origin_in_lpxs: Point<f32>,
    pub font: Rc<Font>,
    pub font_size_in_lpxs: f32,
    pub color: Option<Color>,
    pub id: GlyphId,
    pub cluster: usize,
    pub advance_in_ems: f32,
    pub offset_in_ems: f32,
}

impl LaidoutGlyph {
    pub fn advance_in_lpxs(&self) -> f32 {
        self.advance_in_ems * self.font_size_in_lpxs
    }

    pub fn offset_in_lpxs(&self) -> f32 {
        self.offset_in_ems * self.font_size_in_lpxs
    }

    pub fn ascender_in_lpxs(&self) -> f32 {
        self.font.ascender_in_ems() * self.font_size_in_lpxs
    }

    pub fn descender_in_lpxs(&self) -> f32 {
        self.font.descender_in_ems() * self.font_size_in_lpxs
    }

    pub fn line_gap_in_lpxs(&self) -> f32 {
        self.font.line_gap_in_ems() * self.font_size_in_lpxs
    }

    pub fn rasterize(&self, dpx_per_em: f32) -> Option<RasterizedGlyph> {
        self.font.rasterize_glyph(self.id, dpx_per_em)
    }

    /// Queue this glyph's outline for rasterization before it is drawn.
    /// Returns false when the queue is full and the caller can retry later.
    pub fn prewarm(&self) -> bool {
        self.font.prewarm_glyph(self.id)
    }
}

#[cfg(test)]
mod arco_tests {
    use super::*;

    const CHAT_LINE: &str = "第 115 条测试消息，核对上下滚动。";

    const TEST_FONT: &[u8] = include_bytes!("../../../../fonts/ArcoSansSC-Regular.ttf");

    fn test_family() -> (Rc<FontFamily>, Rc<RefCell<shaper::Shaper>>) {
        test_family_with_data([TEST_FONT.to_vec()])
    }

    fn test_family_with_data(
        data: impl IntoIterator<Item = Vec<u8>>,
    ) -> (Rc<FontFamily>, Rc<RefCell<shaper::Shaper>>) {
        use crate::text::font_face::FontFace;

        let mut settings = Settings::default().loader.rasterizer;
        settings.grayscale_atlas_size = Size::new(8, 8);
        settings.color_atlas_size = Size::new(8, 8);
        let rasterizer = Rc::new(RefCell::new(Rasterizer::new(settings)));
        let fonts: Rc<[Rc<Font>]> = data
            .into_iter()
            .enumerate()
            .map(|(index, data)| {
                Rc::new(Font::new(
                    (index as u64 + 1).into(),
                    rasterizer.clone(),
                    FontFace::from_data_and_index(Rc::new(data), 0).unwrap(),
                    0.0,
                    0.0,
                ))
            })
            .collect();
        let shaper = Rc::new(RefCell::new(shaper::Shaper::new(shaper::Settings {
            cache_size: 1024,
        })));
        (
            Rc::new(FontFamily::new(1_u64.into(), shaper.clone(), fonts)),
            shaper,
        )
    }

    #[test]
    fn fitting_han_shapes_only_the_full_run() {
        let (family, shaper) = test_family();
        let text = "测试消息核对上下滚动";
        let mut fitter = Fitter::new(text.into(), family, 16.0, SegmentKind::Word);

        assert_eq!(fitter.fit(320.0).unwrap().text.as_str(), text);
        assert!(fitter.is_empty());
        assert_eq!(shaper.as_ref().borrow().cached_shape_count(), 1);
    }

    #[test]
    fn fitting_cold_chat_line_does_not_shape_search_prefixes() {
        let (family, shaper) = test_family();
        let mut fitter = Fitter::new(CHAT_LINE.into(), family, 16.0, SegmentKind::Word);
        let standalone_segments = fitter.lens.len();

        assert_eq!(fitter.fit(320.0).unwrap().text.as_str(), CHAT_LINE);
        assert!(fitter.is_empty());
        assert!(shaper.as_ref().borrow().cached_shape_count() <= standalone_segments + 1);
    }

    fn test_font_with_table(tag: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut data = TEST_FONT.to_vec();
        let table_count = u16::from_be_bytes([data[4], data[5]]) as usize;
        let entry = 12
            + 16 * data[12..]
                .chunks_exact(16)
                .take(table_count)
                .position(|table| &table[..4] == tag)
                .unwrap();
        let offset = data.len().next_multiple_of(4);
        data.resize(offset, 0);
        data[entry + 8..entry + 12].copy_from_slice(&(offset as u32).to_be_bytes());
        data[entry + 12..entry + 16].copy_from_slice(&(payload.len() as u32).to_be_bytes());
        data.extend_from_slice(payload);
        data
    }

    #[test]
    fn fitting_chat_line_with_font_fallback_matches_prefix_search() {
        let face = makepad_rustybuzz::ttf_parser::Face::parse(TEST_FONT, 0).unwrap();
        let primary_chars = [' ', '1', '5'];
        let group_count = primary_chars.len() as u32;
        // One Windows Unicode cmap record with a format 12 subtable. Each
        // group maps one character to the original glyph in the bundled font.
        let mut cmap = vec![0, 0, 0, 1, 0, 3, 0, 10, 0, 0, 0, 12, 0, 12, 0, 0];
        cmap.extend(
            [16 + 12 * group_count, 0, group_count]
                .into_iter()
                .flat_map(u32::to_be_bytes),
        );
        for ch in primary_chars {
            let codepoint = ch as u32;
            let glyph = face.glyph_index(ch).unwrap().0 as u32;
            cmap.extend(
                [codepoint, codepoint, glyph]
                    .into_iter()
                    .flat_map(u32::to_be_bytes),
            );
        }

        let primary = test_font_with_table(b"cmap", &cmap);
        let (family, shaper) = test_family_with_data([primary, TEST_FONT.to_vec()]);
        let new_fitter = || Fitter::new(CHAT_LINE.into(), family.clone(), 16.0, SegmentKind::Word);
        let mut fitter = new_fitter();
        let wide = fitter.fit(320.0).unwrap();

        assert!(fitter.is_empty());
        assert_eq!(wide.text.as_str(), CHAT_LINE);
        assert_eq!(wide.glyphs[0].font.id(), 2_u64.into());
        assert!(wide.glyphs[1..6]
            .iter()
            .all(|glyph| glyph.font.id() == 1_u64.into()));
        assert!(wide.glyphs[6..].len() > 1);
        assert!(wide.glyphs[6..]
            .iter()
            .all(|glyph| glyph.font.id() == 2_u64.into()));

        let standalone_segments = segments(CHAT_LINE)
            .into_iter()
            .collect::<std::collections::HashSet<_>>();
        assert!(shaper.as_ref().borrow().cached_shape_count() <= standalone_segments.len() + 1);
        assert!(Rc::ptr_eq(&wide, &new_fitter().fit_prefix(320.0).unwrap()));

        let mut fitter = new_fitter();
        let mut original = new_fitter();
        let mut row_count = 0;
        while !original.is_empty() {
            let expected = original.fit_prefix(96.0).unwrap();
            let actual = fitter.fit(96.0).unwrap();
            assert!(Rc::ptr_eq(&actual, &expected));
            row_count += 1;
        }
        assert!(fitter.is_empty());
        assert!(row_count > 1);
    }

    #[test]
    fn negative_advance_preserves_the_original_prefix_search() {
        let face = makepad_rustybuzz::ttf_parser::Face::parse(TEST_FONT, 0).unwrap();
        let x = face.glyph_index('X').unwrap().0;

        // A default-script kern feature with one SinglePos rule gives X a
        // negative x advance. Keep the bundled font's glyphs and coverage.
        #[rustfmt::skip]
        let gpos = [
            1, 0, 10, 30, 44,                              // GPOS header
            1, 0x4446, 0x4c54, 8, 4, 0, 0, 0xffff, 1, 0, // DFLT Script and LangSys
            1, 0x6b65, 0x726e, 8, 0, 1, 0,               // kern feature
            1, 4, 1, 0, 1, 8,                            // LookupList and SinglePos lookup
            1, 8, 4, (-4000i16) as u16, 1, 1, x,          // SinglePos rule and coverage
        ];
        let gpos: Vec<_> = gpos.into_iter().flat_map(u16::to_be_bytes).collect();
        let (family, _) = test_family_with_data([test_font_with_table(b"GPOS", &gpos)]);
        let text = Substr::from("W W W X");
        let size = 16.0;
        let width = 28.0;
        let whole = family.get_or_shape(text.clone());
        assert!(whole.glyphs.last().unwrap().advance_in_ems < 0.0);
        assert!(whole.width_in_ems * size <= width);

        let mut fitter = Fitter::new(text, family, size, SegmentKind::Word);
        assert_eq!(fitter.fit(width).unwrap().text.as_str(), "W ");
    }

    #[test]
    fn fitting_agrees_with_prefix_search() {
        let (family, _) = test_family();
        for input in [
            CHAT_LINE,
            "准备发到 nas4 做对比，还没（开始）跑。“好”",
            "office AT AV https://example.com/a?b=1 a",
            "1 2 (测试) e\u{301} 👩‍💻 文字",
            "🫥 العربية لا A",
        ] {
            for kind in [
                SegmentKind::Word,
                SegmentKind::Grapheme,
                SegmentKind::PlainGrapheme,
            ] {
                for width in [0.0, 8.0, 32.0, 97.0, 180.0, 320.0] {
                    let mut fitter = Fitter::new(input.into(), family.clone(), 16.0, kind);
                    let mut original = Fitter::new(input.into(), family.clone(), 16.0, kind);
                    while !original.is_empty() {
                        let actual = fitter.fit(width);
                        let expected = original.fit_prefix(width);
                        match (actual, expected) {
                            (Some(actual), Some(expected)) => {
                                assert!(
                                    Rc::ptr_eq(&actual, &expected),
                                    "{input:?}, {kind:?}, {width}"
                                );
                            }
                            (None, None) => {
                                assert_eq!(fitter.pop_next_len(), original.pop_next_len())
                            }
                            result => {
                                panic!("different fit for {input:?}, {kind:?}, {width}: {result:?}")
                            }
                        }
                    }
                    assert!(fitter.is_empty());
                }
            }
        }
    }

    #[test]
    fn wrapped_selection_visits_the_same_rects_in_both_directions() {
        let text = Substr::from("中文abcdef");
        let rows = [(0, 6, 40.), (6, 9, 23.), (9, 12, 21.)]
            .into_iter()
            .enumerate()
            .map(|(i, (start, end, width))| LaidoutRow {
                origin_in_lpxs: Point::new(0., 12. + 18. * i as f32),
                text: text.substr(start..end),
                newline: false,
                width_in_lpxs: width,
                ascender_in_lpxs: 12.,
                descender_in_lpxs: -4.,
                line_gap_in_lpxs: 2.,
                line_spacing_scale: 1.,
                glyphs: Vec::new(),
            })
            .collect();
        let laid = LaidoutText {
            text,
            rows,
            size_in_lpxs: Size::new(40., 54.),
        };
        let start = Cursor {
            index: 0,
            prefer_next_row: false,
        };
        let end = Cursor {
            index: laid.text.len(),
            prefer_next_row: false,
        };
        // A glyphless row places both edges at width. Preserve this zero-width
        // first rectangle for callers, even though the painter skips it.
        for (anchor, cursor) in [(start, end), (end, start)] {
            let sel = Selection { anchor, cursor };
            let mut actual = Vec::new();
            laid.for_each_selection_rect(sel, |r| {
                actual.push((r.rect_in_lpxs.origin.y, r.rect_in_lpxs.size.width))
            });
            assert_eq!(actual, [(0., 0.), (18., 23.), (36., 21.)]);
            assert_eq!(laid.selection_rects(sel).len(), 3);
        }
    }

    #[test]
    fn a_word_cut_between_graphemes_keeps_its_closing_mark() {
        let text = "supercalifragilistic.";
        let mut start = 0;
        let parts: Vec<&str> = grapheme_lens(text)
            .into_iter()
            .map(|len| {
                let part = &text[start..start + len];
                start += len;
                part
            })
            .collect();
        assert_eq!(parts.last(), Some(&"c."));
        assert_eq!(parts.concat(), text);
        assert_eq!(grapheme_lens("(a"), [2]);
    }

    fn segments(text: &str) -> Vec<&str> {
        let mut start = 0;
        word_lens(text)
            .into_iter()
            .map(|len| {
                let segment = &text[start..start + len];
                start += len;
                segment
            })
            .collect()
    }

    #[test]
    fn closing_punctuation_never_starts_a_segment_and_opening_never_ends_one() {
        let parts = segments("准备发到 nas4 做对比，还没（开始）跑。“好”");
        assert!(parts.contains(&"比，"), "{parts:?}");
        assert!(parts.contains(&"（开"), "{parts:?}");
        assert!(parts.contains(&"始）"), "{parts:?}");
        assert!(parts.contains(&"跑。"), "{parts:?}");
        for part in &parts {
            assert!(!part.starts_with(['，', '）', '。', '”']), "{parts:?}");
            assert!(!part.ends_with(['（', '“']), "{parts:?}");
        }
        assert_eq!(parts.concat(), "准备发到 nas4 做对比，还没（开始）跑。“好”");
    }
}
