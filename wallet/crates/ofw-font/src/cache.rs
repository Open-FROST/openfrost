//! This module draws glyphs into coverage masks and keeps them, so each glyph is drawn once per
//! face and size.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use crate::outline::Outline;
use crate::parse::{Font, GlyphId};
use ofw_raster::Mask;

#[cfg(test)]
thread_local! {
    static DRAW_GLYPH_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn take_draw_glyph_calls() -> usize {
    DRAW_GLYPH_CALLS.with(|calls| calls.replace(0))
}

/// These bytes are printable ASCII, from the space to the tilde. The secret path draws the glyphs
/// of exactly these bytes, before any secret exists.
pub(crate) const PRINTABLE_ASCII: RangeInclusive<u8> = b' '..=b'~';

/// The cache empties when it holds this many masks, or when its masks would pass this many
/// bytes. A screen of text uses a few hundred masks and well under a megabyte.
const MAX_GLYPHS: usize = 4096;
const MAX_BYTES: usize = 32 << 20;
/// A glyph wider or taller than this many pixels draws nothing.
const MAX_SIDE: f32 = 2048.0;
/// A glyph whose control polygons run further than this many pixels draws nothing, because
/// filling an outline takes work in proportion to the distance its edges run.
const MAX_TRAVEL: f32 = 4_194_304.0;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    font: u64,
    glyph: GlyphId,
    px: u32,
}

/// `GlyphCache` keeps drawn glyphs by face, glyph and size. Each [`Font::parse`] makes a new
/// face, so one cache serves several faces.
#[derive(Debug, Default)]
pub struct GlyphCache {
    // A BTreeMap avoids Rust's default HashMap, which seeds its hasher from OS randomness.
    glyphs: BTreeMap<Key, Glyph>,
    bytes: usize,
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
        if !self.glyphs.contains_key(&key) {
            let drawn = draw_glyph(font, glyph, px);
            self.make_room(drawn.mask.alpha.len());
            self.glyphs.insert(key, drawn);
        }
        &self.glyphs[&key]
    }

    /// `make_room` empties the cache when one more mask of `bytes` would pass its limits.
    fn make_room(&mut self, bytes: usize) {
        if self.glyphs.len() >= MAX_GLYPHS || self.bytes + bytes > MAX_BYTES {
            self.glyphs.clear();
            self.bytes = 0;
        }
        self.bytes += bytes;
    }
}

/// `draw_printable_ascii` draws the glyph of each byte of [`PRINTABLE_ASCII`] in order, at `px`
/// pixels to the em. It takes no text, so its masks depend only on `font` and `px`. A mask keeps
/// its coverage in an unwiped `Vec`, so only this function builds masks for the secret path. The
/// caller must pass a public font and a size that doesn't depend on a secret.
pub(crate) fn draw_printable_ascii(font: &Font, px: f32) -> Box<[Glyph]> {
    let glyph = |byte: u8| draw_glyph(font, font.glyph(char::from(byte)), px);
    PRINTABLE_ASCII.map(glyph).collect()
}

fn empty_glyph() -> Glyph {
    Glyph {
        mask: Mask {
            width: 0,
            height: 0,
            alpha: Vec::new(),
        },
        left: 0,
        top: 0,
    }
}

/// `pixel_box` gives the mask's top-left pixel and whole-pixel size when the scaled outline fits
/// the side and edge-travel limits.
fn pixel_box(outline: &Outline, scale: f32) -> Option<(f32, f32, u32, u32)> {
    let [left, bottom, right, top] = outline.bounds()?;
    let (x0, y0) = ((left * scale).floor(), (-top * scale).floor());
    let (width, height) = ((right * scale).ceil() - x0, (-bottom * scale).ceil() - y0);
    let sides = (1.0..=MAX_SIDE).contains(&width) && (1.0..=MAX_SIDE).contains(&height);
    let cheap = outline.travel() * scale <= MAX_TRAVEL;
    match sides && cheap {
        true => Some((x0, y0, width as u32, height as u32)),
        false => None,
    }
}

/// `draw_glyph` scales a glyph's outline to pixels, with y pointing down, and fills the smallest
/// mask of whole pixels around the outline.
fn draw_glyph(font: &Font, glyph: GlyphId, px: f32) -> Glyph {
    #[cfg(test)]
    DRAW_GLYPH_CALLS.with(|calls| calls.set(calls.get() + 1));
    if !(px.is_finite() && px > 0.0) {
        return empty_glyph();
    }
    let outline = font.decode(glyph);
    let scale = font.scale(px);
    let Some((x0, y0, width, height)) = pixel_box(&outline, scale) else {
        return empty_glyph();
    };
    let path = outline.to_path(|x, y| (x * scale - x0, -y * scale - y0));
    // The 2048 px side cap fits within the raster limits of 16384 px and 2^26 pixels.
    // A rejected allocation still draws an empty glyph if those limits change.
    let Some(mask) = Mask::from_path(&path, width, height) else {
        return empty_glyph();
    };
    Glyph {
        mask,
        left: x0 as i32,
        top: y0 as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::REGULAR;

    #[test]
    fn the_cache_stays_within_its_byte_limit() {
        let font = Font::parse(REGULAR).unwrap();
        let w = font.glyph('W');
        let mut cache = GlyphCache::new();
        for step in 0..32 {
            cache.glyph(&font, w, 1400.0 + step as f32);
            let held: usize = cache.glyphs.values().map(|g| g.mask.alpha.len()).sum();
            assert_eq!(cache.bytes, held);
            assert!(cache.bytes <= MAX_BYTES, "{} bytes", cache.bytes);
        }
        assert!(cache.glyphs.len() < 32, "the cache never emptied");
    }
}
