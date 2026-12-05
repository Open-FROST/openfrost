//! This module holds the canvas with its colours, rectangles and clip stack, and blends colours
//! into the canvas source-over.

use std::fmt;

use crate::size::pixel_count;

/// This is the most weight a blend gives its colour, alpha 255 at coverage 255.
const FULL_WEIGHT: u32 = 255 * 255;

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

/// `Bounds` is a box of whole pixels, from (`x0`, `y0`) up to but not including (`x1`, `y1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Bounds {
    pub(crate) x0: u32,
    pub(crate) y0: u32,
    pub(crate) x1: u32,
    pub(crate) y1: u32,
}

impl Bounds {
    /// `around` gives the smallest box that holds the area from (`x0`, `y0`) to (`x1`, `y1`),
    /// cut to this box. A NaN edge moves to the low edge. The high edges are cut against the new
    /// low edges, so no box is ever inverted.
    ///
    /// The cut happens on whole numbers, because past 2^24 a `u32` edge can round up as an `f32`.
    pub(crate) fn around(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> Bounds {
        let cut = |v: f64, lo: u32, hi: u32| (v as i64).max(lo.into()).min(hi.into()) as u32;
        let (left, top) = (
            cut(x0.floor(), self.x0, self.x1),
            cut(y0.floor(), self.y0, self.y1),
        );
        Bounds {
            x0: left,
            y0: top,
            x1: cut(x1.ceil(), left, self.x1),
            y1: cut(y1.ceil(), top, self.y1),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.x0 >= self.x1 || self.y0 >= self.y1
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
    clips: Vec<Bounds>,
    #[cfg(test)]
    pub(crate) blend_calls: usize,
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
            clips: Vec::new(),
            #[cfg(test)]
            blend_calls: 0,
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
        let [x0, y0, x1, y1] = if rect.is_drawable() {
            [
                round_clip_edge(rect.x, 0.0),
                round_clip_edge(rect.y, 0.0),
                round_clip_edge(rect.x, rect.w),
                round_clip_edge(rect.y, rect.h),
            ]
        } else {
            [0.0; 4]
        };
        let clip = self.clip().around(x0, y0, x1, y1);
        self.clips.push(clip);
    }

    /// `pop_clip` restores the clip from before the last [`Canvas::push_clip`].
    ///
    /// A `pop_clip` without a `push_clip` is a bug in the caller. Debug builds panic on it, and
    /// release builds leave the whole canvas as the clip.
    pub fn pop_clip(&mut self) {
        debug_assert!(!self.clips.is_empty(), "pop_clip without a push_clip");
        self.clips.pop();
    }

    /// `clip` gives the box that drawing may touch.
    pub(crate) fn clip(&self) -> Bounds {
        let whole = Bounds {
            x0: 0,
            y0: 0,
            x1: self.width,
            y1: self.height,
        };
        self.clips.last().copied().unwrap_or(whole)
    }

    /// `blend` draws `color` over one pixel at `coverage` out of 255. The caller keeps (`x`, `y`)
    /// inside the clip.
    pub(crate) fn blend(&mut self, x: u32, y: u32, color: Color, coverage: u8) {
        #[cfg(test)]
        {
            self.blend_calls += 1;
        }
        let index = self.index(x, y);
        match (coverage, color.a) {
            (0, _) => {}
            (255, 255) => self.pixels[index] = color.premultiplied(),
            _ => self.pixels[index] = over(self.pixels[index], color, coverage),
        }
    }

    fn index(&self, x: u32, y: u32) -> usize {
        y as usize * self.width as usize + x as usize
    }
}

/// `round_clip_edge` rounds the exact sum to a whole pixel, with ties toward positive infinity.
fn round_clip_edge(a: f32, b: f32) -> f64 {
    let (a, b) = (f64::from(a), f64::from(b));
    let s = a + b;
    let bb = s - a;
    let e = (a - (s - bb)) + (b - bb);
    let f = s.floor();
    let frac = s - f;
    // Knuth's two-sum recovers the exact error e. Its magnitude is at most half an ulp of s,
    // so e can only affect rounding when frac is exactly 0.5. A near edge adds zero and is exact.
    if frac > 0.5 || (frac == 0.5 && e >= 0.0) {
        f + 1.0
    } else {
        f
    }
}

impl fmt::Debug for Canvas {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Canvas")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("clips", &self.clips.len())
            .finish_non_exhaustive()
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

/// `mul_div255` gives `a × b / 255`, rounded to the nearest integer, for `a` and `b` up to 255.
fn mul_div255(a: u32, b: u32) -> u32 {
    let t = a * b + 128;
    (t + (t >> 8)) >> 8
}
