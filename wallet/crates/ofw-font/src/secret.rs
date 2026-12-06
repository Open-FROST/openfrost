//! This module lays out and draws secret text, such as backup words, a typed prefix, the
//! completions of a prefix and dice rolls.
//!
//! The text comes in a [`Secret`], and its glyph run lives in a [`Secret`] that is wiped when the
//! run is dropped. The glyphs come from a cache drawn once from a fixed alphabet, so nothing in
//! the cache depends on a secret. Plain text and secret text place glyphs with the same pen, so
//! both draw the same pixels.

use std::fmt;

use ofw_raster::{draw_mask, Color, Surface};
use ofw_secret::Secret;

use crate::cache::{draw_printable_ascii, Glyph, PRINTABLE_ASCII};
use crate::layout::Pen;
use crate::parse::Font;

/// The alphabet is printable ASCII, from the space to the tilde, the bytes whose glyphs the cache
/// draws before any secret exists.
const FIRST: u8 = *PRINTABLE_ASCII.start();
const LAST: u8 = *PRINTABLE_ASCII.end();

/// This is the largest size, in pixels to the em, that a [`SecretGlyphCache`] draws. Backup words
/// at a phone's largest font scale stay far below this size. At this size the cache's 95 masks
/// of IBM Plex Sans take 6.8 MB, and a release build draws them in about 20 ms.
pub const MAX_SECRET_PX: f32 = 512.0;

/// This is the most bytes that one [`SecretRun`] holds. Twenty-four backup words with a space
/// between each pair take at most 215 bytes.
pub const MAX_SECRET_BYTES: usize = 1024;

/// Each glyph of a run takes one byte for its place in the alphabet and four for its pen position.
const GLYPH: usize = 5;
/// After its glyphs, a run keeps its width in four bytes.
const WIDTH: usize = 4;

/// `SecretTextError` says why the secret path refused a request. It holds no part of the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretTextError {
    /// The size is not a number above zero and at most [`MAX_SECRET_PX`].
    Size,
    /// The text holds more than [`MAX_SECRET_BYTES`] bytes.
    TooLong,
    /// The text holds a byte outside printable ASCII.
    OutsideAlphabet,
}

impl fmt::Display for SecretTextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SecretTextError::Size => "the size is outside the secret glyph cache's range",
            SecretTextError::TooLong => "the secret text is too long for one run",
            SecretTextError::OutsideAlphabet => "the secret text holds a byte outside its alphabet",
        })
    }
}

impl std::error::Error for SecretTextError {}

/// `SecretGlyphCache` holds one face's glyphs for printable ASCII at one size.
///
/// The alphabet is the space and the 94 ASCII characters from `!` to `~`. It covers BIP-39 words,
/// digits and the symbols of a full keypad. [`SecretGlyphCache::new`] draws every glyph of the
/// alphabet, and the cache never draws another glyph. So its contents are the same whatever
/// secret it shows. A new font scale needs a new cache.
///
/// Each glyph's mask keeps its coverage in a `Vec` that nothing wipes. That is safe only because
/// the masks show the public alphabet of a public font, at a size that doesn't depend on a secret.
/// Layout and drawing build no mask. A test fails if the code of this module names a function
/// that builds a mask, though the test checks direct names only.
pub struct SecretGlyphCache<'a> {
    font: Font<'a>,
    px: f32,
    glyphs: Box<[Glyph]>,
}

impl<'a> SecretGlyphCache<'a> {
    /// `new` draws the whole alphabet of `font` at `px` pixels to the em.
    ///
    /// The masks depend on `font` and `px` alone, so the font must be public and the size must
    /// not depend on a secret. The size from the user's font scale meets both rules.
    ///
    /// # Errors
    ///
    /// It gives [`SecretTextError::Size`] unless `px` is above zero and at most
    /// [`MAX_SECRET_PX`].
    pub fn new(font: &Font<'a>, px: f32) -> Result<SecretGlyphCache<'a>, SecretTextError> {
        if !(px > 0.0 && px <= MAX_SECRET_PX) {
            return Err(SecretTextError::Size);
        }
        Ok(SecretGlyphCache {
            font: font.clone(),
            px,
            glyphs: draw_printable_ascii(font, px),
        })
    }

    /// `layout` places each byte of `text` on one line, left to right with kerning, one glyph per
    /// byte. Each glyph takes the pen position that [`layout_line`](crate::layout_line) gives the
    /// same glyph.
    ///
    /// The text is ASCII, which covers BIP-39 words, digits and a keypad's symbols. The run keeps
    /// its glyphs in a [`Secret`] from the first byte on, so a refused text leaves nothing behind.
    ///
    /// # Errors
    ///
    /// It gives [`SecretTextError::TooLong`] for text over [`MAX_SECRET_BYTES`] bytes, and
    /// [`SecretTextError::OutsideAlphabet`] for a byte outside printable ASCII, such as a control
    /// character or any byte of a character beyond ASCII.
    pub fn layout(&self, text: &Secret) -> Result<SecretRun<'_>, SecretTextError> {
        let text = text.as_bytes();
        if text.len() > MAX_SECRET_BYTES {
            return Err(SecretTextError::TooLong);
        }
        let mut run = SecretRun {
            cache: self,
            bytes: Secret::zeroed(text.len() * GLYPH + WIDTH),
        };
        let mut pen = Pen::new(&self.font, self.px);
        let (glyphs, width) = run.bytes.as_mut_bytes().split_at_mut(text.len() * GLYPH);
        for (glyph, &byte) in glyphs.chunks_exact_mut(GLYPH).zip(text) {
            if !(FIRST..=LAST).contains(&byte) {
                return Err(SecretTextError::OutsideAlphabet);
            }
            let (_, x) = pen.place(char::from(byte));
            glyph[0] = byte - FIRST;
            glyph[1..].copy_from_slice(&x.to_le_bytes());
        }
        width.copy_from_slice(&pen.x.to_le_bytes());
        Ok(run)
    }
}

impl fmt::Debug for SecretGlyphCache<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretGlyphCache")
            .field("px", &self.px)
            .field("glyphs", &self.glyphs.len())
            .finish_non_exhaustive()
    }
}

/// `SecretRun` is one line of secret text, laid out by a [`SecretGlyphCache`].
///
/// It keeps each glyph's place in the alphabet and its pen position in a [`Secret`], and wipes
/// them when dropped. It borrows its cache, so it always draws with the glyphs of its own layout.
/// It has no `Clone`, and its `Debug` shows `SecretRun(..)` only.
pub struct SecretRun<'c> {
    cache: &'c SecretGlyphCache<'c>,
    bytes: Secret,
}

impl SecretRun<'_> {
    /// `width` gives the run's advance width in pixels, the width of the same text from
    /// [`layout_line`](crate::layout_line).
    pub fn width(&self) -> f32 {
        let bytes = self.bytes.as_bytes();
        read_f32(&bytes[bytes.len() - WIDTH..])
    }

    /// `draw` draws the run into `surface`, with the pen starting at (`x`, `baseline`) in device
    /// pixels. Each glyph lands on the whole pixel nearest its pen position, with no allocation.
    /// A start that is not a finite number draws nothing.
    ///
    /// The pixels of the run are secret too, so a run draws only into a [`Surface`], over pixels
    /// that the caller wipes after use.
    ///
    /// ```
    /// use ofw_font::{Font, SecretGlyphCache, REGULAR};
    /// use ofw_raster::{Color, PixelFormat, PixelLayout, Surface};
    /// use ofw_secret::Secret;
    ///
    /// let font = Font::parse(REGULAR).unwrap();
    /// let cache = SecretGlyphCache::new(&font, 26.0).unwrap();
    /// let run = cache.layout(&Secret::from_bytes(b"abandon")).unwrap();
    /// let layout = PixelLayout {
    ///     width: 120,
    ///     height: 40,
    ///     stride: 480,
    ///     format: PixelFormat::Rgba8888,
    /// };
    /// let mut pixels = vec![0; 480 * 40];
    /// let mut surface = Surface::new(&mut pixels, layout).unwrap();
    /// run.draw(&mut surface, 2.0, 30.0, Color::hex(0x102F3B));
    /// surface.wipe();
    /// ```
    ///
    /// A [`Canvas`](ofw_raster::Canvas) keeps its pixels in a buffer that can be cloned and is
    /// freed without a wipe, so a run can't draw into a canvas.
    ///
    /// ```compile_fail
    /// use ofw_font::{Font, SecretGlyphCache, REGULAR};
    /// use ofw_raster::{Canvas, Color};
    /// use ofw_secret::Secret;
    ///
    /// let font = Font::parse(REGULAR).unwrap();
    /// let cache = SecretGlyphCache::new(&font, 26.0).unwrap();
    /// let run = cache.layout(&Secret::from_bytes(b"abandon")).unwrap();
    /// let mut canvas = Canvas::new(120, 40).unwrap();
    /// run.draw(&mut canvas, 2.0, 30.0, Color::hex(0x102F3B));
    /// ```
    pub fn draw(&self, surface: &mut Surface, x: f32, baseline: f32, color: Color) {
        if !(x.is_finite() && baseline.is_finite()) {
            return;
        }
        let baseline = baseline.round() as i32;
        let glyphs = &self.bytes.as_bytes()[..self.bytes.len() - WIDTH];
        for placed in glyphs.chunks_exact(GLYPH) {
            let glyph = &self.cache.glyphs[usize::from(placed[0])];
            let left = (x + read_f32(&placed[1..])).round() as i32;
            let (left, top) = (
                left.saturating_add(glyph.left),
                baseline.saturating_add(glyph.top),
            );
            draw_mask(surface, &glyph.mask, left, top, color);
        }
    }
}

/// In the unit tests, a drop records the run and arms the drop hook of the `Secret`, whose own
/// drop runs next and wipes the run.
#[cfg(test)]
impl Drop for SecretRun<'_> {
    fn drop(&mut self) {
        ofw_secret::watch::watch(&mut self.bytes);
    }
}

impl fmt::Debug for SecretRun<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretRun(..)")
    }
}

/// `read_f32` reads a little-endian `f32` from the first four of `bytes`.
fn read_f32(bytes: &[u8]) -> f32 {
    let mut word = [0; 4];
    word.copy_from_slice(&bytes[..4]);
    f32::from_le_bytes(word)
}

#[cfg(test)]
mod tests {
    use ofw_raster::{PixelFormat, PixelLayout};
    use ofw_secret::watch::{self, Wiped};

    use super::*;
    use crate::REGULAR;

    const PX: f32 = 26.0;

    fn font() -> Font<'static> {
        Font::parse(REGULAR).unwrap()
    }

    /// `assert_wiped` checks that one buffer of `len` bytes held glyphs, and that the `Secret`'s
    /// own drop left every byte of the buffer zero.
    fn assert_wiped(record: &[Wiped], len: usize) {
        assert_eq!(record.len(), 1, "one buffer is wiped");
        let before = &record[0].before;
        let after = record[0].after();
        assert_eq!((before.len(), after.bytes.len()), (len, len));
        assert!(before.iter().any(|&byte| byte != 0), "the run held glyphs");
        assert_eq!(after.len, 0);
        let zero = after.bytes.iter().all(|&byte| byte == 0);
        assert!(zero, "the wipe left a byte");
    }

    #[test]
    fn dropping_a_run_wipes_its_glyphs() {
        let font = font();
        let cache = SecretGlyphCache::new(&font, PX).unwrap();
        watch::take();
        let run = cache.layout(&Secret::from_bytes(b"abandon")).unwrap();
        drop(run);
        assert_wiped(&watch::take(), 7 * GLYPH + WIDTH);
    }

    #[test]
    fn a_refused_layout_wipes_the_glyphs_placed_before_the_refusal() {
        let font = font();
        let cache = SecretGlyphCache::new(&font, PX).unwrap();
        watch::take();
        let refused = cache.layout(&Secret::from_bytes(b"abc\x01def")).map(|_| ());
        assert_eq!(refused, Err(SecretTextError::OutsideAlphabet));
        let record = watch::take();
        assert_wiped(&record, 7 * GLYPH + WIDTH);
        assert_eq!(record[0].before[..GLYPH], [b'a' - FIRST, 0, 0, 0, 0]);
    }

    #[test]
    fn the_cache_is_the_same_after_drawing_two_different_secrets() {
        let font = font();
        let cache = SecretGlyphCache::new(&font, PX).unwrap();
        let contents = |cache: &SecretGlyphCache| {
            let glyphs = cache.glyphs.iter();
            glyphs
                .map(|glyph| (glyph.mask.clone(), glyph.left, glyph.top))
                .collect::<Vec<_>>()
        };
        let fresh = contents(&cache);
        assert_eq!(fresh.len(), usize::from(LAST - FIRST) + 1);
        assert!(fresh[1..].iter().all(|(mask, ..)| !mask.alpha.is_empty()));
        let layout = PixelLayout {
            width: 200,
            height: 40,
            stride: 800,
            format: PixelFormat::Rgba8888,
        };
        for secret in [&b"abandon"[..], b"zoo 42"] {
            let mut pixels = vec![0; 800 * 40];
            let mut surface = Surface::new(&mut pixels, layout).unwrap();
            let run = cache.layout(&Secret::from_bytes(secret)).unwrap();
            run.draw(&mut surface, 0.0, 30.0, Color::hex(0x102F3B));
            assert!(pixels.iter().any(|&byte| byte != 0), "the run drew nothing");
            assert_eq!(contents(&cache), fresh);
        }
    }
}
