//! This module holds the box of whole pixels that drawing may touch, and the stack of clips that
//! every drawing target keeps.

use crate::canvas::Rect;

/// `Bounds` is a box of whole pixels, from (`x0`, `y0`) up to but not including (`x1`, `y1`).
///
/// It is public only so the crate's sealed drawing trait can name it. Code outside the crate
/// can't name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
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

/// `Clips` is a stack of clip boxes inside a target of fixed size. With no clip pushed, drawing
/// may touch the whole target.
#[derive(Clone)]
pub(crate) struct Clips {
    whole: Bounds,
    stack: Vec<Bounds>,
}

impl Clips {
    /// `new` gives an empty stack for a target of `width × height` pixels.
    pub(crate) fn new(width: u32, height: u32) -> Clips {
        let whole = Bounds {
            x0: 0,
            y0: 0,
            x1: width,
            y1: height,
        };
        Clips {
            whole,
            stack: Vec::new(),
        }
    }

    /// `push` limits drawing to `rect` within the current clip, as
    /// [`Canvas::push_clip`](crate::Canvas::push_clip) describes.
    pub(crate) fn push(&mut self, rect: Rect) {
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
        let clip = self.current().around(x0, y0, x1, y1);
        self.stack.push(clip);
    }

    /// `pop` restores the clip from before the last [`Clips::push`]. Debug builds panic when no
    /// clip is pushed, and release builds leave the whole target as the clip.
    pub(crate) fn pop(&mut self) {
        debug_assert!(!self.stack.is_empty(), "pop_clip without a push_clip");
        self.stack.pop();
    }

    /// `current` gives the box that drawing may touch.
    pub(crate) fn current(&self) -> Bounds {
        self.stack.last().copied().unwrap_or(self.whole)
    }

    /// `depth` gives how many clips are pushed.
    pub(crate) fn depth(&self) -> usize {
        self.stack.len()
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
