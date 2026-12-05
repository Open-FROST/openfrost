//! STAND-IN for `ofw_raster::{Path, Mask}`, until the `ofw-raster` crate lands.
//!
//! `ofw-raster` owns both types. This module copies their interface, so the swap takes three
//! edits. Delete this file, add `ofw-raster` to `Cargo.toml`, and re-export
//! `ofw_raster::{Mask, Path}` from `lib.rs` in place of this module's types. The fill follows the
//! same rule as `ofw-raster`, signed-area accumulation by the non-zero rule, so glyphs keep their
//! look across the swap.

/// This is how far a quadratic curve may stray from the lines that stand in for it, in pixels.
const TOLERANCE: f32 = 0.25;
/// This bounds the lines one curve becomes, whatever its size.
const MAX_SEGMENTS: f32 = 64.0;

type Point = (f32, f32);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Verb {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Close,
}

/// `Path` is an outline made of lines and quadratic curves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    verbs: Vec<Verb>,
}

impl Path {
    /// `new` gives an empty path.
    pub fn new() -> Path {
        Path::default()
    }

    /// `move_to` starts a new contour at a point.
    pub fn move_to(&mut self, x: f32, y: f32) {
        self.verbs.push(Verb::Move((x, y)));
    }

    /// `line_to` draws a line to a point.
    pub fn line_to(&mut self, x: f32, y: f32) {
        self.verbs.push(Verb::Line((x, y)));
    }

    /// `quad_to` draws a quadratic curve to `(x, y)`, pulled toward the control point `(cx, cy)`.
    pub fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.verbs.push(Verb::Quad((cx, cy), (x, y)));
    }

    /// `close` joins the contour's last point to its first.
    pub fn close(&mut self) {
        self.verbs.push(Verb::Close);
    }

    /// `map` gives the same path with every point moved by `f`.
    pub fn map(&self, f: impl Fn(f32, f32) -> (f32, f32)) -> Path {
        let point = |(x, y): Point| f(x, y);
        let verbs = self.verbs.iter().map(|verb| match *verb {
            Verb::Move(to) => Verb::Move(point(to)),
            Verb::Line(to) => Verb::Line(point(to)),
            Verb::Quad(control, to) => Verb::Quad(point(control), point(to)),
            Verb::Close => Verb::Close,
        });
        Path {
            verbs: verbs.collect(),
        }
    }

    /// `lines` flattens the path into lines, and closes every contour, as a fill needs.
    fn lines(&self) -> Vec<(Point, Point)> {
        let mut lines = Vec::new();
        let (mut start, mut pen) = ((0.0, 0.0), (0.0, 0.0));
        for verb in &self.verbs {
            match *verb {
                Verb::Move(to) => {
                    lines.push((pen, start));
                    start = to;
                }
                Verb::Line(to) => lines.push((pen, to)),
                Verb::Quad(control, to) => flatten(pen, control, to, &mut lines),
                Verb::Close => lines.push((pen, start)),
            }
            pen = match *verb {
                Verb::Move(to) | Verb::Line(to) | Verb::Quad(_, to) => to,
                Verb::Close => start,
            };
        }
        lines.push((pen, start));
        lines
    }
}

/// `flatten` splits a quadratic curve into lines that stay within [`TOLERANCE`] of the curve.
fn flatten(from: Point, control: Point, to: Point, lines: &mut Vec<(Point, Point)>) {
    let bend = (from.0 - 2.0 * control.0 + to.0).hypot(from.1 - 2.0 * control.1 + to.1);
    let steps = (bend / (8.0 * TOLERANCE))
        .sqrt()
        .ceil()
        .clamp(1.0, MAX_SEGMENTS);
    let mut previous = from;
    for step in 1..=steps as u32 {
        let t = step as f32 / steps;
        let u = 1.0 - t;
        let point = (
            u * u * from.0 + 2.0 * u * t * control.0 + t * t * to.0,
            u * u * from.1 + 2.0 * u * t * control.1 + t * t * to.1,
        );
        lines.push((previous, point));
        previous = point;
    }
}

/// `Mask` holds one coverage value per pixel, row by row, from 0 (empty) to 255 (covered).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mask {
    /// This is the mask's width in pixels.
    pub width: u32,
    /// This is the mask's height in pixels.
    pub height: u32,
    /// These are the coverage values, `width` to a row.
    pub alpha: Vec<u8>,
}

impl Mask {
    /// `from_path` fills a path into a mask of the given size, by the non-zero rule. The mask's
    /// top-left pixel covers the path's points from (0, 0) to (1, 1).
    pub fn from_path(path: &Path, width: u32, height: u32) -> Mask {
        let mut area = Area::new(width as usize, height as usize);
        for (from, to) in path.lines() {
            area.line(from, to);
        }
        area.into_mask()
    }
}

/// `Area` accumulates signed area, so a running sum along each row gives that row's coverage.
struct Area {
    width: usize,
    height: usize,
    /// Each row has two cells more than the mask, so an edge at the right border has room.
    stride: usize,
    cells: Vec<f32>,
}

impl Area {
    fn new(width: usize, height: usize) -> Area {
        let stride = width + 2;
        let cells = vec![0.0; stride * height];
        Area {
            width,
            height,
            stride,
            cells,
        }
    }

    /// `line` adds an edge, a row at a time. An edge going down adds area and one going up
    /// takes it away.
    fn line(&mut self, from: Point, to: Point) {
        let finite = [from.0, from.1, to.0, to.1].iter().all(|v| v.is_finite());
        if !finite || from.1 == to.1 {
            return;
        }
        let (sign, top, bottom) = match from.1 < to.1 {
            true => (1.0, from, to),
            false => (-1.0, to, from),
        };
        let slope = (bottom.0 - top.0) / (bottom.1 - top.1);
        let first = top.1.max(0.0) as usize;
        let last = (bottom.1.ceil().max(0.0) as usize).min(self.height);
        for row in first..last {
            let y0 = (row as f32).max(top.1);
            let y1 = ((row + 1) as f32).min(bottom.1);
            if y1 > y0 {
                let x0 = top.0 + (y0 - top.1) * slope;
                let x1 = top.0 + (y1 - top.1) * slope;
                self.span(row, x0, x1, (y1 - y0) * sign);
            }
        }
    }

    /// `span` adds the piece of an edge that lies within one row, a pixel column at a time.
    fn span(&mut self, row: usize, x0: f32, x1: f32, height: f32) {
        let limit = self.width as f32;
        let left = x0.min(x1).clamp(0.0, limit);
        let right = x0.max(x1).clamp(0.0, limit);
        let mut column = left.floor();
        if right <= column + 1.0 {
            self.cell(row, column as usize, (left + right) / 2.0 - column, height);
            return;
        }
        let run = right - left;
        while column < right {
            let (from, to) = (left.max(column), right.min(column + 1.0));
            let share = height * (to - from) / run;
            self.cell(row, column as usize, (from + to) / 2.0 - column, share);
            column += 1.0;
        }
    }

    /// `cell` splits an edge piece's area between its own pixel and the pixel to its right, by
    /// where the piece crosses its pixel.
    fn cell(&mut self, row: usize, column: usize, middle: f32, height: f32) {
        let at = row * self.stride + column;
        self.cells[at] += height * (1.0 - middle);
        self.cells[at + 1] += height * middle;
    }

    fn into_mask(self) -> Mask {
        let mut alpha = Vec::with_capacity(self.width * self.height);
        for row in self.cells.chunks_exact(self.stride) {
            let mut sum = 0.0;
            for &cell in &row[..self.width] {
                sum += cell;
                alpha.push((f32::min(sum.abs(), 1.0) * 255.0).round() as u8);
            }
        }
        Mask {
            width: self.width as u32,
            height: self.height as u32,
            alpha,
        }
    }
}
