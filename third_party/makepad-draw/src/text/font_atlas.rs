use {
    super::{
        font::{FontId, GlyphId},
        geom::{Point, Rect, Size},
        image::{Image, Bgra, Subimage, SubimageMut, R},
        num::Zero,
    },
    std::{collections::HashMap, fs::File, io::BufWriter, path::Path, slice},
};

#[derive(Clone, Debug)]
pub struct FontAtlas<T> {
    needs_reset: bool,
    // Arco Mobile: how often the atlas was reset, see `resets`.
    resets: u64,
    image: Image<T>,
    dirty_rect: Rect<usize>,
    current_point: Point<usize>,
    current_row_height: usize,
    cached_glyph_image_rects: HashMap<GlyphImageKey, Rect<usize>>,
}

impl<T> FontAtlas<T> {
    pub fn new(size: Size<usize>) -> Self
    where
        T: Clone + Default,
    {
        Self {
            needs_reset: false,
            resets: 0,
            image: Image::new(size),
            dirty_rect: Rect::ZERO,
            current_point: Point::ZERO,
            current_row_height: 0,
            cached_glyph_image_rects: HashMap::new(),
        }
    }

    pub fn needs_reset(&self) -> bool {
        self.needs_reset
    }

    /// Arco Mobile: how much of the atlas height glyphs take, from 0 to 1. Glyphs fill it row by
    /// row, and a glyph that no longer fits resets it, dropping every glyph in it.
    pub fn filled(&self) -> f32 {
        (self.current_point.y + self.current_row_height) as f32 / self.size().height as f32
    }

    /// Arco Mobile: how often the atlas was reset, so a caller can tell its glyphs went.
    pub fn resets(&self) -> u64 {
        self.resets
    }

    pub fn size(&self) -> Size<usize> {
        self.image.size()
    }

    pub fn dirty_rect(&self) -> Rect<usize> {
        self.dirty_rect
    }

    pub fn image(&self) -> &Image<T> {
        &self.image
    }

    pub unsafe fn replace_pixels(&mut self, pixels: Vec<T>) -> Vec<T> {
        self.image.replace_pixels(pixels)
    }

    pub fn take_dirty_image(&mut self) -> Subimage<'_, T> {
        let dirty_rect = self.dirty_rect;
        self.dirty_rect = Rect::ZERO;
        self.image.subimage(dirty_rect)
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn contains_glyph_image(&self, key: &GlyphImageKey) -> bool {
        self.cached_glyph_image_rects.contains_key(key)
    }

    pub fn get_or_allocate_glyph_image(&mut self, key: GlyphImageKey) -> Option<GlyphImage<'_, T>> {
        if let Some(rect) = self.cached_glyph_image_rects.get(&key) {
            return Some(GlyphImage::Cached(*rect));
        }
        let rect = self.allocate_glyph_image(key.size)?;
        self.cached_glyph_image_rects.insert(key.clone(), rect);
        Some(GlyphImage::Allocated(self.image.subimage_mut(rect)))
    }

    fn allocate_glyph_image(&mut self, size: Size<usize>) -> Option<Rect<usize>> {
        if self.current_point.x + size.width > self.size().width {
            self.current_point.x = 0;
            self.current_point.y += self.current_row_height;
            self.current_row_height = 0;
        }
        if self.current_point.y + size.height > self.size().height {
            self.needs_reset = true;
            return None;
        }
        let origin = self.current_point;
        self.current_point.x += size.width;
        self.current_row_height = self.current_row_height.max(size.height);
        let rect = Rect::new(origin, size);
        // The empty sentinel has its origin at (0, 0). Including that point
        // would upload everything above a new glyph on every scroll frame.
        self.dirty_rect = if self.dirty_rect.size == Size::new(0, 0) {
            rect
        } else {
            self.dirty_rect.union(rect)
        };
        Some(rect)
    }

    pub fn reset_if_needed(&mut self) -> bool {
        if !self.needs_reset() {
            return false;
        }
        self.needs_reset = false;
        self.resets += 1;
        self.dirty_rect = Rect::ZERO;
        self.current_point = Point::ZERO;
        self.current_row_height = 0;
        self.cached_glyph_image_rects.clear();
        true
    }
}

pub type GrayscaleAtlas = FontAtlas<R>;

impl GrayscaleAtlas {
    pub fn save_to_png(&self, path: impl AsRef<Path>) {
        let file = File::create(path).unwrap();
        let writer = BufWriter::new(file);
        let size = self.size();
        let mut encoder = png::Encoder::new(writer, size.width as u32, size.height as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        let pixels = self.image.as_pixels();
        let data = unsafe { slice::from_raw_parts(pixels.as_ptr() as *const u8, pixels.len()) };
        writer.write_image_data(&data).unwrap();
    }
}

pub type ColorAtlas = FontAtlas<Bgra>;

impl ColorAtlas {
    pub fn save_to_png(&self, path: impl AsRef<Path>) {
        let file = File::create(path).unwrap();
        let writer = BufWriter::new(file);
        let size = self.size();
        let mut encoder = png::Encoder::new(writer, size.width as u32, size.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        let pixels = self.image.as_pixels();
        let data = unsafe { slice::from_raw_parts(pixels.as_ptr() as *const u8, pixels.len() * 4) };
        writer.write_image_data(&data).unwrap();
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct GlyphImageKey {
    pub font_id: FontId,
    pub glyph_id: GlyphId,
    pub size: Size<usize>,
}

#[derive(Debug)]
pub enum GlyphImage<'a, T> {
    Cached(Rect<usize>),
    Allocated(SubimageMut<'a, T>),
}

#[cfg(test)]
mod atlas_update_tests {
    use super::*;
    #[test]
    fn subsequent_uploads_only_include_new_rows() {
        let mut atlas=GrayscaleAtlas::new(Size::new(128,128));
        atlas.allocate_glyph_image(Size::new(128,60)).unwrap();
        atlas.take_dirty_image();
        atlas.allocate_glyph_image(Size::new(30,12)).unwrap();
        atlas.allocate_glyph_image(Size::new(24,20)).unwrap();
        let dirty=atlas.take_dirty_image().bounds();
        assert_eq!(dirty.origin,Point::new(0,60));
        assert_eq!(dirty.size,Size::new(54,20));
        assert_eq!(atlas.dirty_rect(),Rect::ZERO);
    }
}
