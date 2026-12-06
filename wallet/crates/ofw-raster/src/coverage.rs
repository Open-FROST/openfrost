//! This module turns lines into coverage masks by signed-area accumulation, the method font-rs
//! uses. It works in `f64` and cuts every line to the mask's box first, so far coordinates keep
//! their precision near the box.

use crate::cells::Cells;
use crate::path::{Path, Vertex};
use crate::size::pixel_count;

/// Below this width a span counts as vertical, where the exact formula would divide by almost
/// nothing. Its error is at most 1/8 of the width.
const NARROW: f64 = 1e-6;

/// `Mask` holds coverage, from 0 for none to 255 for full, for a box of pixels row by row.
///
/// The coverage sits in a plain `Vec`, which can be cloned and printed and is freed without a
/// wipe. So a mask must never hold the shape of a secret. [`fill_path`](crate::fill_path) blends
/// from its own wiped buffer and builds no mask.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mask {
    /// This is the width in pixels.
    pub width: u32,
    /// This is the height in pixels.
    pub height: u32,
    /// This holds `width × height` coverage values, row by row from the top.
    pub alpha: Vec<u8>,
}

impl Mask {
    /// `from_path` gives the coverage of `path` over the pixels from (0, 0) to (`width`,
    /// `height`), by the non-zero rule as the crate docs describe.
    /// It returns `None` for a zero side, a side over [`crate::MAX_SIDE`] or an area over
    /// [`crate::MAX_PIXELS`], even when the path is empty. The accumulation buffer is wiped, but
    /// the mask is not, so `path` must not trace a secret.
    pub fn from_path(path: &Path, width: u32, height: u32) -> Option<Mask> {
        let mut coverage = Coverage::new(width, height)?;
        if path.extent().is_some() {
            path.lines(|a, b| coverage.add_line(a, b));
        }
        Some(coverage.into_mask())
    }
}

/// `to_alpha` turns a covered share of a pixel into a coverage value. NaN gives no coverage.
pub(crate) fn to_alpha(share: f64) -> u8 {
    (share.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// `Coverage` accumulates, in each cell of a row, the change in coverage that the lines crossing
/// the row make at that cell. A running sum along the row then gives each pixel's coverage,
/// weighted by winding. The cells are wiped when the coverage is dropped.
pub(crate) struct Coverage {
    width: usize,
    height: usize,
    cells: Cells,
}

impl Coverage {
    /// `new` gives an empty box of `width × height` pixels.
    ///
    /// It rejects dimensions outside the canvas allocation limits.
    pub(crate) fn new(width: u32, height: u32) -> Option<Coverage> {
        let len = pixel_count(width, height)?;
        let (width, height) = (width as usize, height as usize);
        Some(Coverage {
            width,
            height,
            cells: Cells::zeroed(len),
        })
    }

    /// `add_line` adds the line from `a` to `b`, after cutting it to the box.
    ///
    /// The parts above and below the box change no pixel inside the box. A part right of the box
    /// changes none either, and a part left of the box changes every pixel in its rows by its
    /// whole winding, so it moves to the box's left edge.
    pub(crate) fn add_line(&mut self, a: Vertex, b: Vertex) {
        let finite = [a.x, a.y, b.x, b.y].iter().all(|v| v.is_finite());
        if !finite || a.y == b.y {
            return;
        }
        let (winding, edge) = if a.y < b.y {
            (1.0, Edge { top: a, bottom: b })
        } else {
            (-1.0, Edge { top: b, bottom: a })
        };
        let (top, bottom) = (edge.top.y.max(0.0), edge.bottom.y.min(self.height as f64));
        if top >= bottom {
            return;
        }
        let crossings = [edge.y_at(0.0), edge.y_at(self.width as f64)];
        let mut cuts = [
            top,
            bottom,
            crossings[0].unwrap_or(top),
            crossings[1].unwrap_or(top),
        ];
        cuts.sort_by(f64::total_cmp);
        for pair in cuts.windows(2) {
            self.add_piece(&edge, pair[0].max(top), pair[1].min(bottom), winding);
        }
    }

    /// `add_piece` adds the part of `edge` from `y0` to `y1`, which lies on one side of each
    /// vertical edge of the box.
    fn add_piece(&mut self, edge: &Edge, y0: f64, y1: f64, winding: f64) {
        if y0 >= y1 {
            return;
        }
        let right = self.width as f64;
        let (x0, x1) = (edge.x_at(y0), edge.x_at(y1));
        let middle = (x0 + x1) / 2.0;
        if middle >= right {
            return;
        }
        let (x0, x1) = if middle <= 0.0 {
            (0.0, 0.0)
        } else {
            (x0.clamp(0.0, right), x1.clamp(0.0, right))
        };
        let piece = Edge {
            top: Vertex { x: x0, y: y0 },
            bottom: Vertex { x: x1, y: y1 },
        };
        self.add_rows(&piece, winding);
    }

    /// `add_rows` adds a piece that lies inside the box, one row at a time.
    fn add_rows(&mut self, piece: &Edge, winding: f64) {
        let (top, bottom) = (piece.top.y, piece.bottom.y);
        for row in top.floor() as usize..bottom.ceil() as usize {
            let (y0, y1) = (top.max(row as f64), bottom.min(row as f64 + 1.0));
            if y0 < y1 {
                let (x0, x1) = (piece.x_at(y0), piece.x_at(y1));
                self.add_span(row, x0, x1, winding * (y1 - y0));
            }
        }
    }

    /// `add_span` adds a line's crossing of one row, from `xa` to `xb` inside the box, which
    /// changes the winding by `d` for every pixel to its right.
    fn add_span(&mut self, row: usize, xa: f64, xb: f64, d: f64) {
        let (x0, x1) = if xa < xb { (xa, xb) } else { (xb, xa) };
        let last = self.width - 1;
        let first = (x0.floor() as usize).min(last);
        let end = (x1.ceil() as usize).clamp(first, last);
        let start = row * self.width;
        let mut before = 0.0;
        for i in first..=end {
            let now = d * share_right(i as f64, x0, x1);
            self.cells.add(start + i, (now - before) as f32);
            before = now;
        }
    }

    /// `for_each` sums each row and calls `visit` with each pixel's column, row and coverage,
    /// row by row from the top. The absolute value of the sum, up to 1, gives the non-zero rule
    /// with anti-aliasing.
    pub(crate) fn for_each(&self, mut visit: impl FnMut(u32, u32, u8)) {
        for y in 0..self.height {
            let mut sum = 0.0;
            for (x, cell) in (0..).zip(self.cells.run(y * self.width, self.width)) {
                sum += f64::from(cell);
                visit(x, y as u32, to_alpha(sum.abs()));
            }
        }
    }

    /// `into_mask` gives the coverage of every pixel as a mask.
    pub(crate) fn into_mask(self) -> Mask {
        let mut alpha = Vec::with_capacity(self.width * self.height);
        self.for_each(|_, _, coverage| alpha.push(coverage));
        let (width, height) = (self.width as u32, self.height as u32);
        Mask {
            width,
            height,
            alpha,
        }
    }
}

/// `Edge` is a line from `top` down to `bottom`, which lies strictly lower.
struct Edge {
    top: Vertex,
    bottom: Vertex,
}

impl Edge {
    /// `x_at` gives where the edge's line crosses the height `y`.
    fn x_at(&self, y: f64) -> f64 {
        let t = (y - self.top.y) / (self.bottom.y - self.top.y);
        self.top.x + t * (self.bottom.x - self.top.x)
    }

    /// `y_at` gives the height where the edge crosses `x`, if it crosses strictly between its
    /// ends.
    fn y_at(&self, x: f64) -> Option<f64> {
        let (from, to) = (self.top.x - x, self.bottom.x - x);
        let crosses = (from < 0.0 && to > 0.0) || (from > 0.0 && to < 0.0);
        let t = from / (from - to);
        crosses.then_some(self.top.y + t * (self.bottom.y - self.top.y))
    }
}

/// `share_right` gives the share of pixel column `i` that lies right of a line crossing the row
/// from `x0` to `x1`, averaged along the line.
///
/// For a line at `x` the share is `clamp(i + 1 − x, 0, 1)`, and `x` runs evenly from `x0` to
/// `x1`, so the average is the integral of that ramp divided by `x1 − x0`.
fn share_right(i: f64, x0: f64, x1: f64) -> f64 {
    if x1 - x0 < NARROW {
        return (i + 1.0 - (x0 + x1) / 2.0).clamp(0.0, 1.0);
    }
    let integral = ramp_integral(i + 1.0 - x0) - ramp_integral(i + 1.0 - x1);
    (integral / (x1 - x0)).clamp(0.0, 1.0)
}

/// `ramp_integral` integrates `clamp(s, 0, 1)` from 0 up to `s`.
fn ramp_integral(s: f64) -> f64 {
    if s <= 0.0 {
        0.0
    } else if s < 1.0 {
        s * s / 2.0
    } else {
        s - 0.5
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows near the side limit each take their own share, and the walk down the rows finishes.
    #[test]
    fn rows_near_the_side_limit_take_their_own_share() {
        let top = 16_334.0;
        let mut coverage = Coverage::new(1, crate::MAX_SIDE).unwrap();
        let a = Vertex { x: 0.5, y: top };
        let b = Vertex {
            x: 0.5,
            y: top + 40.0,
        };
        coverage.add_line(a, b);
        assert_eq!(coverage.cells.get(16_344), 0.5);
        assert_eq!(coverage.cells.get(16_364), 0.5);
        assert_eq!(coverage.cells.get(16_365), 0.5);
        assert_eq!(coverage.cells.get(16_234), 0.0);
    }
}
