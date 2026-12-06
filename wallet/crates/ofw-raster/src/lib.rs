//! This crate draws into a buffer of pixels on the CPU and writes the buffer as a PNG. It is the
//! bottom layer of the wallet's GUI toolkit, so the toolkit needs no GPU and no third-party code.
//!
//! # Units
//!
//! Every coordinate here is in device pixels, as an `f32`, and the toolkit above converts from
//! logical points at the window's scale factor. A [`Canvas`] holds premultiplied RGBA8 pixels
//! packed as `0xAARRGGBB`. A [`Color`] has straight alpha, and every drawing call blends it
//! source-over in premultiplied space.
//!
//! # Drawing
//!
//! - [`fill_rect`] and [`stroke_rect`] take each pixel's exact share of the rectangle, so a
//!   rectangle on whole pixels draws with sharp edges.
//! - [`fill_path`] fills lines and quadratic curves by the non-zero rule, with anti-aliasing from
//!   a signed-area accumulation buffer like font-rs's. Curves become lines within 0.25 pixels,
//!   and the fill works in `f64`.
//! - [`fill_rounded_rect`] computes edges in `f64` and clips distant edges before storing its
//!   rounded corners as a path in `f32`.
//! - [`draw_mask`] blends a colour through a coverage [`Mask`], such as a glyph's, and
//!   [`Mask::from_path`] makes a mask from a path.
//! - [`Canvas::push_clip`] and [`Canvas::pop_clip`] limit drawing to a rectangle of whole pixels.
//!
//! Every drawing call takes any [`Target`]. Only this crate implements the trait, so each target
//! clips and blends through the same code.
//!
//! # Surfaces
//!
//! A [`Surface`] draws into bytes that the caller lends, such as the pixels of a locked Android
//! bitmap, and allocates no pixel buffer. [`PixelLayout`] gives its width, height, stride in bytes
//! and [`PixelFormat`]. `Rgba8888` keeps each pixel's bytes as red, green, blue and alpha in
//! memory, matching an Android `ARGB_8888` bitmap locked through the NDK
//! (`AndroidBitmap_lockPixels`). A Java `int` colour uses another layout. `Bgra8888` keeps bytes
//! as blue, green, red and alpha. Both hold premultiplied alpha.
//!
//! - [`Surface::new`] refuses a size outside the limits below, a stride shorter than `width × 4`,
//!   and bytes that don't number exactly `stride × height`.
//! - Drawing and [`Surface::clear`] touch only the first `width × 4` bytes of each row. The rest of
//!   each row is padding, and keeps the bytes the caller gave.
//! - [`Surface::wipe`] writes zero to every byte the surface borrows, padding included, with
//!   volatile writes.
//! - A surface has no `Clone`, and its `Debug` shows the layout and no pixels.
//!
//! # Secrets
//!
//! A fill keeps its coverage cells in an `ofw_secret::Secret`, whose drop wipes those cells when
//! the fill ends, even during a panic. [`fill_rect`], [`stroke_rect`] and [`draw_mask`] allocate
//! no coverage cells. Only a fill's coverage cells are wiped. A [`Path`], a [`Mask`], a clip
//! rectangle and the outline of a rounded rectangle keep their geometry in plain memory that
//! nothing wipes. Callers must therefore pass only public geometry to a path, a mask, a clip or a
//! rounded rectangle. Geometry that depends on a secret, such as a secret run's width, isn't
//! public.
//!
//! The pixels of a secret are secret too. A [`Surface`] lends the caller's pixels, and the caller
//! wipes them after use, with [`Surface::wipe`] or on its own. A [`Canvas`] keeps its pixels in a
//! buffer that can be cloned and is freed without a wipe.
//!
//! [`Mask::from_path`] wipes its accumulation buffer too, but the [`Mask`] it gives keeps its
//! coverage in a plain `Vec` with no wipe. So a mask suits public shapes, such as the glyphs of a
//! fixed alphabet, and never the shape of a secret.
//!
//! # Limits
//!
//! - **Allocation.** [`Canvas::new`] and [`Mask::from_path`] return `None` for a zero side, a
//!   side over [`MAX_SIDE`] or an area over [`MAX_PIXELS`]. An 8K display fits, and each pixel
//!   or coverage accumulation buffer stays at or under 256 MiB. Canvas dimensions are fixed
//!   at construction and read through [`Canvas::width`] and [`Canvas::height`].
//! - **Seams.** Each call blends on its own. Two fills that meet on a fractional edge each cover
//!   the shared pixel in part, and the pixel shows a faint seam. The toolkit should put shared
//!   edges on whole device pixels, or draw both shapes as one path.
//! - **Winding.** A pixel's coverage is its average winding, up to 1. That matches the exact
//!   non-zero area wherever the winding inside the pixel takes only the values 0 and 1, or only
//!   0 and −1. Overlapping contours, or contours of opposite direction that share a pixel, can
//!   make that pixel lighter or darker than the exact area.
//! - **Curves.** A curve becomes at most 1,024 lines. That keeps the 0.25-pixel tolerance while
//!   the curve's bend, `|p0 − 2c + p1|`, stays within 2^20 pixels, which holds for any curve on
//!   a screen. A curve bent further strays further.
//! - **Numbers.** A NaN or an infinity in a rectangle, a border width, a radius or a path point
//!   draws nothing. A [`Path`] stores coordinates in `f32`, which keeps whole-pixel precision up to
//!   2^24 pixels. Further out, coordinates lose whole pixels and edges near the canvas can drift,
//!   while nothing draws outside the clip.
//!
//! # PNG
//!
//! [`encode_png`] writes a canvas as a PNG with stored, uncompressed deflate blocks. The toolkit's
//! snapshot tests compare these PNGs, so the tests need no image codec.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod canvas;
mod cells;
mod clip;
mod coverage;
mod fill;
mod path;
mod png;
mod size;
mod surface;
mod target;
#[cfg(test)]
mod test_target;

pub use canvas::{Canvas, Color, Rect};
pub use coverage::Mask;
pub use fill::{draw_mask, fill_path, fill_rect, fill_rounded_rect, stroke_rect};
pub use path::Path;
pub use png::encode_png;
pub use size::{MAX_PIXELS, MAX_SIDE};
pub use surface::{PixelFormat, PixelLayout, Surface, SurfaceError};
pub use target::Target;
