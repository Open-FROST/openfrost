//! This module holds the canvas, a buffer of pixels that the crate owns, with its colours and
//! rectangles.

use std::fmt;

use crate::clip::{Bounds, Clips};
use crate::size::pixel_count;
use crate::target::{Pixels, Spot, Target};

/// `Color` is a colour in sRGB with straight alpha, so `r`, `g` and `b` aren't multiplied by `a`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    /// This is the red channel.
    pub r: u8,
    /// This is the green channel.
    pub g: u8,
    /// This is the blue channel.
    pub b: u8,
    /// This is the alpha channel, where 255 is opaque.
    pub a: u8,
}

impl Color {
    /// This colour is transparent black.
    pub const TRANSPARENT: Color = Color {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };

    /// `hex` gives the opaque colour written `#RRGGBB`, as in `Color::hex(0x102F3B)`.
    ///
    /// # Panics
    ///
    /// It panics when `rgb` holds more than 24 bits, which catches a colour written with alpha.
    pub const fn hex(rgb: u32) -> Color {
        assert!(rgb <= 0xFF_FFFF, "Color::hex takes #RRGGBB, with no alpha");
        Color {
            r: (rgb >> 16) as u8,
            g: (rgb >> 8) as u8,
            b: rgb as u8,
            a: 255,
        }
    }

    /// `premultiplied` packs the colour as `0xAARRGGBB`, with each colour channel multiplied by
    /// alpha.
    pub(crate) fn premultiplied(self) -> u32 {
        let a = u32::from(self.a);
        let channel = |c: u8| mul_div255(u32::from(c), a);
        (a << 24) | (channel(self.r) << 16) | (channel(self.g) << 8) | channel(self.b)
    }
}

/// `Rect` is a rectangle in device pixels, from its top-left corner at (`x`, `y`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    /// This is the left edge.
    pub x: f32,
    /// This is the top edge.
    pub y: f32,
    /// This is the width.
    pub w: f32,
    /// This is the height.
    pub h: f32,
}

impl Rect {
    /// `new` gives the rectangle with its top-left corner at (`x`, `y`).
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    /// `is_drawable` is true when all four edges are finite and the area isn't empty.
    pub(crate) fn is_drawable(&self) -> bool {
        let edges = self.edges();
        edges.iter().all(|v| v.is_finite()) && self.w > 0.0 && self.h > 0.0
    }

    /// `edges` gives the left, top, right and bottom edges without rounding sums to `f32`.
    pub(crate) fn edges(&self) -> [f64; 4] {
        let (x, y) = (f64::from(self.x), f64::from(self.y));
        [x, y, x + f64::from(self.w), y + f64::from(self.h)]
    }
}

/// `Canvas` is a buffer of device pixels, each premultiplied RGBA8 packed as `0xAARRGGBB`.
///
/// Every drawing call blends source-over into the canvas, inside the current clip.
#[derive(Clone)]
pub struct Canvas {
    width: u32,
    height: u32,
    pixels: Vec<u32>,
    clips: Clips,
}

impl Canvas {
    /// `new` gives a transparent canvas.
    ///
    /// It returns `None` for a zero side, a side over [`crate::MAX_SIDE`] or an area over
    /// [`crate::MAX_PIXELS`].
    pub fn new(width: u32, height: u32) -> Option<Canvas> {
        let len = pixel_count(width, height)?;
        Some(Canvas {
            width,
            height,
            pixels: vec![0; len],
            clips: Clips::new(width, height),
        })
    }

    /// `width` gives the canvas width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// `height` gives the canvas height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// `pixel` gives the premultiplied pixel at (`x`, `y`), packed as `0xAARRGGBB`.
    ///
    /// # Panics
    ///
    /// It panics when the pixel lies outside the canvas.
    pub fn pixel(&self, x: u32, y: u32) -> u32 {
        assert!(
            x < self.width && y < self.height,
            "({x}, {y}) is off the canvas"
        );
        self.pixels[self.index(x, y)]
    }

    /// `pixels` gives every pixel, row by row from the top, in the same form as [`Canvas::pixel`].
    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }

    /// `clear` sets every pixel to `color`, without blending, and ignores the clip.
    pub fn clear(&mut self, color: Color) {
        self.pixels.fill(color.premultiplied());
    }

    /// `push_clip` limits drawing to `rect` within the current clip, until the matching
    /// [`Canvas::pop_clip`].
    ///
    /// Each edge rounds to the nearest whole pixel, so a clipped edge stays sharp at any scale,
    /// and two clips that share an edge neither overlap nor leave a gap. A clip edge on a
    /// fractional pixel can cut into a shape's anti-aliased edge on the same line, so the toolkit
    /// should give its clips whole-pixel edges. Each edge rounds from its exact sum.
    /// A rectangle with non-finite coordinates or non-positive dimensions blocks all drawing
    /// until the matching pop.
    pub fn push_clip(&mut self, rect: Rect) {
        self.clips.push(rect);
    }

    /// `pop_clip` restores the clip from before the last [`Canvas::push_clip`].
    ///
    /// A `pop_clip` without a `push_clip` is a bug in the caller. Debug builds panic on it, and
    /// release builds leave the whole canvas as the clip.
    pub fn pop_clip(&mut self) {
        self.clips.pop();
    }

    fn index(&self, x: u32, y: u32) -> usize {
        y as usize * self.width as usize + x as usize
    }
}

impl Pixels for Canvas {
    fn clip(&self) -> Bounds {
        self.clips.current()
    }

    fn get(&self, at: Spot) -> u32 {
        self.pixels[self.index(at.x, at.y)]
    }

    fn set(&mut self, at: Spot, pixel: u32) {
        let index = self.index(at.x, at.y);
        self.pixels[index] = pixel;
    }
}

impl Target for Canvas {}

impl fmt::Debug for Canvas {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Canvas")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("clips", &self.clips.depth())
            .finish_non_exhaustive()
    }
}

/// `mul_div255` gives `a × b / 255`, rounded to the nearest integer, for `a` and `b` up to 255.
fn mul_div255(a: u32, b: u32) -> u32 {
    let t = a * b + 128;
    (t + (t >> 8)) >> 8
}
