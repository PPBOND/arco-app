use super::{
    font::{Font, FontId, GlyphId},
    font_atlas::{ColorAtlas, GlyphImage, GlyphImageKey, GrayscaleAtlas},
    geom::{Point, Rect, Size},
    glyph_outline::GlyphOutline,
    image::{Image, SubimageMut, R},
    sdfer,
    sdfer::Sdfer,
};
//use std::{fs::File, io::BufWriter, path::Path, slice};

#[cfg(not(target_family = "wasm"))]
mod prewarm;
#[cfg(not(target_family = "wasm"))]
use std::cell::OnceCell;

const OUTLINE_DPXS_PER_EM: f32 = 64.0;

// Outline glyphs always use the same field size in this build. Keep a bounded
// direct-mapped index so repeated draws can bypass both the font bounds map and
// the atlas image map. Collisions are misses, never approximate matches.
const OUTLINE_SLOTS: usize = 2048;

#[derive(Clone, Copy, Debug)]
struct OutlineHit {
    font: FontId,
    id: GlyphId,
    epoch: u64,
    glyph: RasterizedGlyph,
}

#[derive(Debug)]
pub struct Rasterizer {
    outlines: Box<[Option<OutlineHit>]>,
    sdfer: Sdfer,
    grayscale_atlas: GrayscaleAtlas,
    color_atlas: ColorAtlas,
    #[cfg(not(target_family = "wasm"))]
    prewarmer: OnceCell<Option<prewarm::Worker>>,
}

impl Rasterizer {
    pub fn new(settings: Settings) -> Self {
        Self {
            outlines: vec![None; OUTLINE_SLOTS].into_boxed_slice(),
            sdfer: Sdfer::new(settings.sdfer),
            grayscale_atlas: GrayscaleAtlas::new(settings.grayscale_atlas_size),
            color_atlas: ColorAtlas::new(settings.color_atlas_size),
            #[cfg(not(target_family = "wasm"))]
            prewarmer: OnceCell::new(),
        }
    }

    pub fn sdfer(&self) -> &Sdfer {
        &self.sdfer
    }

    pub fn grayscale_atlas(&self) -> &GrayscaleAtlas {
        &self.grayscale_atlas
    }

    pub fn color_atlas(&self) -> &ColorAtlas {
        &self.color_atlas
    }

    pub fn grayscale_atlas_mut(&mut self) -> &mut GrayscaleAtlas {
        &mut self.grayscale_atlas
    }

    pub fn color_atlas_mut(&mut self) -> &mut ColorAtlas {
        &mut self.color_atlas
    }

    fn cached_outline(&self, font: FontId, id: GlyphId) -> Option<RasterizedGlyph> {
        let hit = self.outlines[id as usize % OUTLINE_SLOTS].as_ref()?;
        (hit.epoch == self.grayscale_atlas.resets() && hit.id == id && hit.font == font)
            .then_some(hit.glyph)
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn prewarm_glyph(&mut self, font: &Font, glyph_id: GlyphId) -> bool {
        if self.cached_outline(font.id(), glyph_id).is_some()
            || self.prewarmer.get().is_some_and(Option::is_none)
        {
            return true;
        }
        let mut outline = None;
        let Some(bounds) = font.glyph_outline_bounds_in_ems(glyph_id, &mut outline) else {
            return true;
        };
        let coverage_size = glyph_outline_image_size(bounds.size, OUTLINE_DPXS_PER_EM);
        let settings = self.sdfer.settings();
        let size = coverage_size + Size::from(settings.padding) * 2;
        let atlas_size = self.grayscale_atlas.size();
        if coverage_size.width == 0
            || coverage_size.height == 0
            || size.width > prewarm::MAX_IMAGE_SIDE.min(atlas_size.width)
            || size.height > prewarm::MAX_IMAGE_SIDE.min(atlas_size.height)
        {
            return true;
        }
        let key = GlyphImageKey {
            font_id: font.id(),
            glyph_id,
            size,
        };
        if self.grayscale_atlas.contains_glyph_image(&key) {
            return true;
        }
        self.prewarmer.get_or_init(|| prewarm::Worker::start(settings));
        self.prewarmer.get_mut().and_then(Option::as_mut).is_none_or(|worker| {
            worker.enqueue(key, coverage_size, || outline.or_else(|| font.glyph_outline(glyph_id)))
        })
    }

    #[cfg(target_family = "wasm")]
    pub(super) fn prewarm_glyph(&mut self, _font: &Font, _glyph_id: GlyphId) -> bool {
        true
    }

    /// Drop queued prewarming requests while keeping completed fields available.
    pub fn cancel_prewarm(&mut self) {
        #[cfg(not(target_family = "wasm"))]
        if let Some(worker) = self.prewarmer.get_mut().and_then(Option::as_mut) {
            worker.cancel_pending();
        }
    }

    pub fn rasterize_glyph(
        &mut self,
        font: &Font,
        glyph_id: GlyphId,
        dpxs_per_em: f32,
    ) -> Option<RasterizedGlyph> {
        if let Some(rasterized_glyph) = self.rasterize_glyph_outline(font, glyph_id, dpxs_per_em) {
            return Some(rasterized_glyph);
        };
        if let Some(rasterized_glyph) =
            self.rasterize_glyph_raster_image(font, glyph_id, dpxs_per_em)
        {
            return Some(rasterized_glyph);
        }
        None
    }
    /*
    pub fn save_to_png(item:&Image<R>, path: impl AsRef<Path>) {
        let file = File::create(path).unwrap();
        let writer = BufWriter::new(file);
        let size = item.size();
        let mut encoder = png::Encoder::new(writer, size.width as u32, size.height as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        let pixels = item.as_pixels();
        let data = unsafe { slice::from_raw_parts(pixels.as_ptr() as *const u8, pixels.len()) };
        writer.write_image_data(&data).unwrap();
    }
    */
    fn rasterize_glyph_outline(
        &mut self,
        font: &Font,
        glyph_id: GlyphId,
        _dpxs_per_em: f32,
    ) -> Option<RasterizedGlyph> {
        // Arco Mobile: one distance field of 64 device pixels per em for every outline glyph,
        // the size upstream gives text under 32 device pixels per em. Upstream doubles it for
        // larger text, which on a phone is all body text: four times the rasterizing work for
        // each new glyph, and a 4096² atlas full after about 900 CJK glyphs.
        let slot = glyph_id as usize % OUTLINE_SLOTS;
        let epoch = self.grayscale_atlas.resets();
        if let Some(glyph) = self.cached_outline(font.id(), glyph_id) {
            return Some(glyph);
        }
        let dpxs_per_em = OUTLINE_DPXS_PER_EM;
        let mut outline = None;
        let bounds_in_ems = font.glyph_outline_bounds_in_ems(glyph_id, &mut outline)?;
        let atlas_image_size = glyph_outline_image_size(bounds_in_ems.size, dpxs_per_em);
        let atlas_image_padding = self.sdfer.settings().padding;
        let key = GlyphImageKey {
            font_id: font.id(),
            glyph_id,
            size: atlas_image_size + Size::from(atlas_image_padding) * 2,
        };
        let atlas_image_bounds = match self.grayscale_atlas.get_or_allocate_glyph_image(key.clone())? {
            GlyphImage::Cached(rect) => rect,
            GlyphImage::Allocated(mut sdf) => {
                #[cfg(not(target_family = "wasm"))]
                let copied = self.prewarmer.get_mut().and_then(Option::as_mut)
                    .is_some_and(|worker| worker.copy_ready(&key, &mut sdf));
                #[cfg(target_family = "wasm")]
                let copied = false;
                if !copied {
                    let outline = outline.unwrap_or_else(|| font.glyph_outline(glyph_id).unwrap());
                    rasterize_outline(&mut self.sdfer, &outline, atlas_image_size, &mut sdf);
                }
                sdf.bounds()
            }
        };

        let glyph = RasterizedGlyph {
            atlas_kind: AtlasKind::Grayscale,
            atlas_size: self.grayscale_atlas().size(),
            atlas_image_bounds,
            atlas_image_padding,
            origin_in_dpxs: bounds_in_ems.origin * dpxs_per_em,
            dpxs_per_em,
        };
        self.outlines[slot] = Some(OutlineHit {
            font: font.id(),
            id: glyph_id,
            epoch,
            glyph,
        });
        Some(glyph)
    }

    fn rasterize_glyph_raster_image(
        &mut self,
        font: &Font,
        glyph_id: GlyphId,
        dpxs_per_em: f32,
    ) -> Option<RasterizedGlyph> {
        const PADDING: usize = 2;

        let raster_image = font.glyph_raster_image(glyph_id, dpxs_per_em)?;
        let atlas_image_bounds =
            match self
                .color_atlas
                .get_or_allocate_glyph_image(GlyphImageKey {
                    font_id: font.id(),
                    glyph_id,
                    size: raster_image.decode_size() + Size::from(2 * PADDING),
                })? {
                GlyphImage::Cached(rect) => rect,
                GlyphImage::Allocated(mut image) => {
                    let size = image.size();
                    image = image.subimage_mut(Rect::from(size).unpad(PADDING));
                    raster_image.decode(&mut image);
                    image.bounds()
                }
            };
        return Some(RasterizedGlyph {
            atlas_kind: AtlasKind::Color,
            atlas_size: self.color_atlas.size(),
            atlas_image_bounds,
            atlas_image_padding: PADDING,
            origin_in_dpxs: raster_image.origin_in_dpxs(),
            dpxs_per_em: raster_image.dpxs_per_em(),
        });
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub sdfer: sdfer::Settings,
    pub grayscale_atlas_size: Size<usize>,
    pub color_atlas_size: Size<usize>,
}

#[derive(Clone, Copy, Debug)]
pub struct RasterizedGlyph {
    pub atlas_kind: AtlasKind,
    pub atlas_size: Size<usize>,
    pub atlas_image_bounds: Rect<usize>,
    pub atlas_image_padding: usize,
    pub origin_in_dpxs: Point<f32>,
    pub dpxs_per_em: f32,
}

#[derive(Clone, Copy, Debug)]
pub enum AtlasKind {
    Grayscale,
    Color,
}

fn glyph_outline_image_size(size_in_ems: Size<f32>, dpxs_per_em: f32) -> Size<usize> {
    let size_in_dpxs = size_in_ems * dpxs_per_em;
    Size::new(
        size_in_dpxs.width.ceil() as usize,
        size_in_dpxs.height.ceil() as usize,
    )
}

fn rasterize_outline(
    sdfer: &mut Sdfer,
    outline: &GlyphOutline,
    coverage_size: Size<usize>,
    output: &mut SubimageMut<'_, R>,
) {
    let mut coverage = Image::new(coverage_size);
    outline.rasterize(OUTLINE_DPXS_PER_EM, &mut coverage.subimage_mut(coverage_size.into()));
    sdfer.coverage_to_sdf(&coverage.subimage(coverage_size.into()), output);
}

/*
use {
    crate::{
        font_atlas::CxFontAtlas,
        font_loader::{FontId, FontLoader},
        sdf_glyph_rasterizer::SdfGlyphRasterizer,
        svg_glyph_rasterizer::SvgGlyphRasterizer,
    },
    makepad_platform::*,
    std::{
        collections::HashMap,
        fs::{File, OpenOptions},
        io::{self, Read, Write},
        path::Path,
    },
};

#[derive(Debug)]
pub struct GlyphRasterizer {
    sdf_glyph_rasterizer: SdfGlyphRasterizer,
    svg_glyph_rasterizer: SvgGlyphRasterizer,
    cache: Cache,
}

impl GlyphRasterizer {
    pub fn new(cache_dir: Option<&Path>) -> Self {
        Self {
            sdf_glyph_rasterizer: SdfGlyphRasterizer::new(),
            svg_glyph_rasterizer: SvgGlyphRasterizer::new(),
            cache: Cache::new(cache_dir).expect("failed to load glyph raster cache"),
        }
    }

    pub fn get_or_rasterize_glyph(
        &mut self,
        font_loader: &mut FontLoader,
        font_atlas: &mut CxFontAtlas,
        Command {
            mode,
            params:
                params @ Params {
                    font_id,
                    atlas_page_id,
                    glyph_id,
                },
            ..
        }: Command,
    ) -> RasterizedGlyph<'_> {
        let font = font_loader[font_id].as_mut().unwrap();
        let atlas_page = &font.atlas_pages[atlas_page_id];
        let font_size = atlas_page.font_size_in_device_pixels;
        let font_path = font_loader.path(font_id).unwrap();
        let key = CacheKey::new(&font_path, glyph_id, font_size);
        if !self.cache.contains_key(&key) {
            self.cache
                .insert_with(key, |output| match mode {
                    Mode::Sdf => self.sdf_glyph_rasterizer.rasterize_sdf_glyph(
                        font_loader,
                        font_atlas,
                        params,
                        output,
                    ),
                    Mode::Svg => self.svg_glyph_rasterizer.rasterize_svg_glyph(
                        font_loader,
                        font_atlas,
                        params,
                        output,
                    ),
                })
                .expect("failed to update glyph raster cache")
        }
        self.cache.get(key).unwrap()
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Command {
    pub mode: Mode,
    pub params: Params,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Mode {
    Svg,
    Sdf,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Params {
    pub font_id: FontId,
    pub atlas_page_id: usize,
    pub glyph_id: usize,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct RasterizedGlyph<'a> {
    pub size: SizeUsize,
    pub bytes: &'a [u8],
}

#[derive(Debug)]
struct Cache {
    data: Vec<u8>,
    data_file: Option<File>,
    index: HashMap<CacheKey, CacheIndexEntry>,
    index_file: Option<File>,
}

impl Cache {
    fn new(dir: Option<&Path>) -> io::Result<Self> {
        let mut data_file = match dir {
            Some(dir) => Some(
                OpenOptions::new()
                    .create(true)
                    .read(true)
                    .write(true)
                    .open(dir.join("glyph_raster_data"))?,
            ),
            None => None,
        };

        let mut data = Vec::new();
        if let Some(data_file) = &mut data_file {
            data_file.read_to_end(&mut data)?;
        }

        let mut index_file = match dir {
            Some(dir) => Some(
                OpenOptions::new()
                    .create(true)
                    .read(true)
                    .write(true)
                    .open(dir.join("glyph_raster_index"))?,
            ),
            None => None,
        };

        let mut index = HashMap::new();
        if let Some(index_file) = &mut index_file {
            loop {
                let mut buffer = [0; 32];
                match index_file.read_exact(&mut buffer) {
                    Ok(_) => (),
                    Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => break,
                    Err(error) => return Err(error),
                }
                index.insert(
                    CacheKey::from_bytes(buffer[0..8].try_into().unwrap()),
                    CacheIndexEntry::from_bytes(buffer[8..32].try_into().unwrap()),
                );
            }
        }
        Ok(Self {
            data,
            data_file,
            index,
            index_file,
        })
    }

    fn contains_key(&self, key: &CacheKey) -> bool {
        self.index.contains_key(key)
    }

    fn get(&self, key: CacheKey) -> Option<RasterizedGlyph<'_>> {
        let CacheIndexEntry { size, offset, len } = self.index.get(&key).copied()?;
        Some(RasterizedGlyph {
            size,
            bytes: &self.data[offset..][..len],
        })
    }

    fn insert_with(
        &mut self,
        key: CacheKey,
        f: impl FnOnce(&mut Vec<u8>) -> SizeUsize,
    ) -> io::Result<()> {
        let offset = self.data.len();
        let size = f(&mut self.data);
        let len = self.data.len() - offset;
        if let Some(data_file) = &mut self.data_file {
            data_file.write_all(&self.data[offset..][..len])?;
        }
        let index_entry = CacheIndexEntry { size, offset, len };
        self.index.insert(key, index_entry);
        if let Some(index_file) = &mut self.index_file {
            let mut buffer = [0; 32];
            buffer[0..8].copy_from_slice(&key.to_bytes());
            buffer[8..32].copy_from_slice(&index_entry.to_bytes());
            index_file.write_all(&buffer)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct CacheKey(LiveId);

impl CacheKey {
    fn new(font_path: &str, glyph_id: usize, font_size: f64) -> Self {
        Self(
            LiveId::empty()
                .bytes_append(font_path.as_bytes())
                .bytes_append(&glyph_id.to_ne_bytes())
                .bytes_append(&font_size.to_ne_bytes()),
        )
    }

    fn from_bytes(bytes: [u8; 8]) -> Self {
        Self(LiveId(u64::from_be_bytes(bytes)))
    }

    fn to_bytes(self) -> [u8; 8] {
        self.0 .0.to_be_bytes()
    }
}

#[derive(Clone, Copy, Debug)]
struct CacheIndexEntry {
    size: SizeUsize,
    offset: usize,
    len: usize,
}

impl CacheIndexEntry {
    fn from_bytes(bytes: [u8; 24]) -> Self {
        Self {
            size: SizeUsize {
                width: u32::from_be_bytes(bytes[0..4].try_into().unwrap())
                    .try_into()
                    .unwrap(),
                height: u32::from_be_bytes(bytes[4..8].try_into().unwrap())
                    .try_into()
                    .unwrap(),
            },
            offset: u64::from_be_bytes(bytes[8..16].try_into().unwrap())
                .try_into()
                .unwrap(),
            len: u64::from_be_bytes(bytes[16..24].try_into().unwrap())
                .try_into()
                .unwrap(),
        }
    }

    fn to_bytes(self) -> [u8; 24] {
        let mut bytes = [0; 24];
        bytes[0..4].copy_from_slice(&u32::try_from(self.size.width).unwrap().to_be_bytes());
        bytes[4..8].copy_from_slice(&u32::try_from(self.size.height).unwrap().to_be_bytes());
        bytes[8..16].copy_from_slice(&u64::try_from(self.offset).unwrap().to_be_bytes());
        bytes[16..24].copy_from_slice(&u64::try_from(self.len).unwrap().to_be_bytes());
        bytes
    }
}
*/

#[cfg(test)]
mod outline_tests {
    use super::*;

    #[test]
    fn a_colliding_id_another_font_or_a_reset_must_miss() {
        let mut r = Rasterizer::new(Settings {
            grayscale_atlas_size: Size::new(8, 8),
            color_atlas_size: Size::new(8, 8),
            sdfer: sdfer::Settings { padding: 4, radius: 8.0, cutoff: 0.25 },
        });
        let font = FontId::from(1_u64);
        r.outlines[7] = Some(OutlineHit {
            font,
            id: 7,
            epoch: 0,
            glyph: RasterizedGlyph {
                atlas_kind: AtlasKind::Grayscale,
                atlas_size: Size::new(8, 8),
                atlas_image_bounds: Rect::new(Point::new(0, 0), Size::new(4, 4)),
                atlas_image_padding: 1,
                origin_in_dpxs: Point::new(0., 0.),
                dpxs_per_em: 64.,
            },
        });
        assert!(r.cached_outline(font, 7).is_some());
        assert!(r.cached_outline(FontId::from(2_u64), 7).is_none());
        assert!(r.cached_outline(font, 7 + OUTLINE_SLOTS as u16).is_none());
        let _ = r.grayscale_atlas.get_or_allocate_glyph_image(GlyphImageKey {
            font_id: font,
            glyph_id: 9,
            size: Size::new(4, 10),
        });
        assert!(r.grayscale_atlas.reset_if_needed());
        assert!(r.cached_outline(font, 7).is_none());
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn prewarmed_han_glyph_matches_synchronous_atlas_pixels() {
        use crate::text::font_face::FontFace;
        use std::{cell::RefCell, rc::Rc, thread, time::{Duration, Instant}};

        let settings = Settings {
            grayscale_atlas_size: Size::new(256, 256),
            color_atlas_size: Size::new(8, 8),
            sdfer: sdfer::Settings { padding: 5, radius: 7.5, cutoff: 0.37 },
        };
        let data = Rc::new(include_bytes!("../../../../fonts/ArcoSansSC-Regular.ttf").to_vec());
        let build_font = |rasterizer: Rc<RefCell<Rasterizer>>| {
            Font::new(
                FontId::from(1_u64),
                rasterizer,
                FontFace::from_data_and_index(data.clone(), 0).unwrap(),
                0.0,
                0.0,
            )
        };
        let warmed = Rc::new(RefCell::new(Rasterizer::new(settings)));
        let synchronous = Rc::new(RefCell::new(Rasterizer::new(settings)));
        let warm_font = build_font(warmed.clone());
        let sync_font = build_font(synchronous.clone());
        let glyph_id = warm_font.ttf_parser_face().glyph_index('测').unwrap().0;
        assert!(warm_font.prewarm_glyph(glyph_id));
        let bounds = warm_font.glyph_outline_bounds_in_ems(glyph_id, &mut None).unwrap();
        let key = GlyphImageKey {
            font_id: warm_font.id(),
            glyph_id,
            size: glyph_outline_image_size(bounds.size, OUTLINE_DPXS_PER_EM)
                + Size::from(settings.sdfer.padding) * 2,
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        while !warmed.borrow().prewarmer.get().unwrap().as_ref().unwrap().is_ready(&key) {
            assert!(Instant::now() < deadline, "prewarmed field never completed");
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(warmed.borrow().grayscale_atlas.filled(), 0.0);

        for size in [Size::new(256, 9), Size::new(11, 7)] {
            let reserved = GlyphImageKey { font_id: FontId::from(0_u64), glyph_id: 0, size };
            assert!(warmed.borrow_mut().grayscale_atlas.get_or_allocate_glyph_image(reserved).is_some());
        }
        let warm_glyph = warm_font.rasterize_glyph(glyph_id, 86.0).unwrap();
        let sync_glyph = sync_font.rasterize_glyph(glyph_id, 86.0).unwrap();
        assert_eq!(warm_glyph.atlas_image_bounds.origin, Point::new(11, 9));
        assert_eq!(warm_glyph.atlas_image_bounds.size, sync_glyph.atlas_image_bounds.size);
        assert_eq!(warm_glyph.atlas_image_padding, sync_glyph.atlas_image_padding);
        assert_eq!(warm_glyph.origin_in_dpxs, sync_glyph.origin_in_dpxs);
        assert_eq!(warm_glyph.dpxs_per_em, sync_glyph.dpxs_per_em);
        let warmed = warmed.borrow();
        let synchronous = synchronous.borrow();
        assert!(!warmed.prewarmer.get().unwrap().as_ref().unwrap().is_ready(&key));
        assert_eq!(
            warmed.grayscale_atlas.image().subimage(warm_glyph.atlas_image_bounds).to_image(),
            synchronous.grayscale_atlas.image().subimage(sync_glyph.atlas_image_bounds).to_image(),
        );
    }
}
