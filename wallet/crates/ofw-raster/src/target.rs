//! This module holds the trait that every drawing call draws through, and the source-over blend
//! that every target shares.

use crate::canvas::Color;
use crate::clip::Bounds;

/// This is the most weight a blend gives its colour, alpha 255 at coverage 255.
const FULL_WEIGHT: u32 = 255 * 255;

/// `Target` is a buffer of pixels that takes the output of every drawing call. A
/// [`Canvas`](crate::Canvas) owns its pixels, and a [`Surface`](crate::Surface) borrows a
/// caller's pixels.
///
/// Only this crate implements `Target`, so every target clips and blends with the same code.
/// Outside code cannot name or implement the private supertrait `Pixels`. These examples fail to
/// compile.
///
/// ```compile_fail
/// struct Outside;
///
/// impl ofw_raster::Target for Outside {}
/// ```
///
/// ```compile_fail
/// fn f(_: &dyn ofw_raster::Pixels) {}
/// ```
///
/// ```compile_fail
/// struct Outside;
///
/// impl ofw_raster::Pixels for Outside {}
/// ```
///
/// Code outside the crate can't reach a target's pixels through a `Target` bound either, so it
/// can't write past the clip or into a surface's padding. Each pixel call takes a private `Spot`
/// position rather than raw coordinates. Neither constructing `Spot` nor passing raw coordinates
/// compiles outside this crate.
///
/// ```compile_fail
/// let _ = ofw_raster::Spot { x: 0, y: 0 };
/// ```
///
/// ```compile_fail
/// fn poke(target: &mut impl ofw_raster::Target) {
///     target.set(0, 0, 0);
/// }
/// ```
///
/// ```compile_fail
/// fn poke(target: &mut impl ofw_raster::Target) {
///     target.set(Default::default(), 0xFFFF_FFFF);
/// }
/// ```
///
/// ```compile_fail
/// fn poke(target: &mut impl ofw_raster::Target) {
///     target.blend((0_u32, 0_u32).into(), ofw_raster::Color::hex(0xFFFFFF), 255);
/// }
/// ```
///
/// ```compile_fail
/// fn peek(target: &impl ofw_raster::Target) -> u32 {
///     target.get(Default::default())
/// }
/// ```
pub trait Target: Pixels {}

/// `Spot` is the position of a pixel that this crate's drawing code keeps inside the clip.
///
/// Only this crate can make a `Spot`, so code outside the crate can't call the [`Pixels`] methods
/// that take one, even through a [`Target`] bound.
#[derive(Clone, Copy)]
pub struct Spot {
    pub(crate) x: u32,
    pub(crate) y: u32,
}

/// `Pixels` reads and writes one premultiplied pixel, packed as `0xAARRGGBB`.
///
/// It is public only because [`Target`] names it as a supertrait. It lives in a private module, so
/// code outside the crate can neither name nor implement the trait.
pub trait Pixels {
    /// `clip` gives the box that drawing may touch.
    fn clip(&self) -> Bounds;

    /// `get` gives the pixel at `at`.
    fn get(&self, at: Spot) -> u32;

    /// `set` writes the pixel at `at`.
    fn set(&mut self, at: Spot, pixel: u32);

    /// `blend` draws `color` over the pixel at `at`, at `coverage` out of 255.
    fn blend(&mut self, at: Spot, color: Color, coverage: u8) {
        match (coverage, color.a) {
            (0, _) => {}
            (255, 255) => self.set(at, color.premultiplied()),
            _ => self.set(at, over(self.get(at), color, coverage)),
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
