//! This module draws glyphs into coverage masks and keeps them, so each glyph is drawn once per
//! face and size.

use std::collections::HashMap;

use crate::parse::{Font, GlyphId};
use crate::raster::Mask;

/// The cache empties when it holds this many masks. A screen of text uses a few hundred.
const MAX_GLYPHS: usize = 4096;
/// A glyph bigger than this many pixels draws nothing. That's a glyph over 2048 px square.
const MAX_PIXELS: f32 = 4_194_304.0;

/// `Glyph` is one glyph drawn at one size. The mask's top-left pixel sits `left` pixels right of
/// the pen and `top` pixels below the baseline, so `top` is negative for ink above the baseline.
#[derive(Debug)]
pub struct Glyph {
    /// This is the glyph's coverage, with no hinting and grayscale anti-aliasing.
    pub mask: Mask,
    /// This is the mask's offset from the pen, in whole pixels.
    pub left: i32,
    /// This is the mask's offset from the baseline, in whole pixels, with y pointing down.
    pub top: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Key {
    font: u64,
    glyph: GlyphId,
    px: u32,
}

/// `GlyphCache` keeps drawn glyphs by face, glyph and size. Each [`Font::parse`] makes a new
/// face, so one cache serves several faces.
#[derive(Debug, Default)]
pub struct GlyphCache {
    glyphs: HashMap<Key, Glyph>,
}

impl GlyphCache {
    /// `new` gives an empty cache.
    pub fn new() -> GlyphCache {
        GlyphCache::default()
    }

    /// `mask` gives a glyph's mask at `px` pixels to the em. [`GlyphCache::glyph`] also gives
    /// where the mask goes.
    pub fn mask(&mut self, font: &Font, glyph: GlyphId, px: f32) -> &Mask {
        &self.glyph(font, glyph, px).mask
    }

    /// `glyph` gives a glyph drawn at `px` pixels to the em, and draws the glyph on the first
    /// call. A size that isn't a positive finite number draws nothing.
    pub fn glyph(&mut self, font: &Font, glyph: GlyphId, px: f32) -> &Glyph {
        let key = Key {
            font: font.id(),
            glyph,
            px: px.to_bits(),
        };
        if self.glyphs.len() >= MAX_GLYPHS && !self.glyphs.contains_key(&key) {
            self.glyphs.clear();
        }
        self.glyphs
            .entry(key)
            .or_insert_with(|| draw(font, glyph, px))
    }
}

/// `draw` scales a glyph's outline to pixels, with y pointing down, and fills the smallest
/// mask of whole pixels around the outline.
fn draw(font: &Font, glyph: GlyphId, px: f32) -> Glyph {
    let empty = Glyph {
        mask: Mask {
            width: 0,
            height: 0,
            alpha: Vec::new(),
        },
        left: 0,
        top: 0,
    };
    if !(px.is_finite() && px > 0.0) {
        return empty;
    }
    let outline = font.decode(glyph);
    let Some([left, bottom, right, top]) = outline.bounds() else {
        return empty;
    };
    let scale = font.scale(px);
    let (x0, y0) = ((left * scale).floor(), (-top * scale).floor());
    let (width, height) = ((right * scale).ceil() - x0, (-bottom * scale).ceil() - y0);
    let fits = width >= 1.0 && height >= 1.0 && width * height <= MAX_PIXELS;
    if !fits {
        return empty;
    }
    let path = outline.to_path(|x, y| (x * scale - x0, -y * scale - y0));
    Glyph {
        mask: Mask::from_path(&path, width as u32, height as u32),
        left: x0 as i32,
        top: y0 as i32,
    }
}
