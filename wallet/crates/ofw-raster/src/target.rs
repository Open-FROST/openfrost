//! This module holds the trait that every drawing call draws through, and the source-over blend
//! that every target shares.

use crate::canvas::Color;
use crate::clip::Bounds;

/// This is the most weight a blend gives its colour, alpha 255 at coverage 255.
const FULL_WEIGHT: u32 = 255 * 255;

/// `Target` is a buffer of pixels that the drawing calls draw into. A [`Canvas`](crate::Canvas)
/// owns its pixels, and a [`Surface`](crate::Surface) borrows a caller's pixels.
///
/// Only this crate implements `Target`, so every target clips and blends with the same code.
pub trait Target: Pixels {}

/// `Pixels` reads and writes one premultiplied pixel, packed as `0xAARRGGBB`.
///
/// It is public only so [`Target`] can name it. It lives in a private module, so code outside the
/// crate can't name it or implement it.
pub trait Pixels {
    /// `clip` gives the box that drawing may touch.
    fn clip(&self) -> Bounds;

    /// `get` gives the pixel at (`x`, `y`), which lies inside the target.
    fn get(&self, x: u32, y: u32) -> u32;

    /// `set` writes the pixel at (`x`, `y`), which lies inside the target.
    fn set(&mut self, x: u32, y: u32, pixel: u32);

    /// `blend` draws `color` over one pixel at `coverage` out of 255. The caller keeps (`x`, `y`)
    /// inside the clip.
    fn blend(&mut self, x: u32, y: u32, color: Color, coverage: u8) {
        match (coverage, color.a) {
            (0, _) => {}
            (255, 255) => self.set(x, y, color.premultiplied()),
            _ => self.set(x, y, over(self.get(x, y), color, coverage)),
        }
    }
}

/// `over` blends `color` at `coverage` over the premultiplied pixel `dest`, source-over.
///
/// With the weight `w = alpha × coverage` out of 255 × 255, each premultiplied channel becomes
/// `(c × w + d × (255² − w)) / 255²`. One rounding at the end keeps every channel within half a
/// level of the exact blend, where rounding after each multiplication could drift by two levels.
fn over(dest: u32, color: Color, coverage: u8) -> u32 {
    let weight = u32::from(color.a) * u32::from(coverage);
    let keep = FULL_WEIGHT - weight;
    let channel = |source: u8, shift: u32| {
        let blended = u32::from(source) * weight + ((dest >> shift) & 0xFF) * keep;
        ((blended + FULL_WEIGHT / 2) / FULL_WEIGHT) << shift
    };
    channel(255, 24) | channel(color.r, 16) | channel(color.g, 8) | channel(color.b, 0)
}
