//! This module holds paths of lines and quadratic curves, and flattens them into lines for the
//! fill.

use std::ops::Sub;

use crate::canvas::Rect;

/// The lines that stand in for a curve stray from the curve by at most this many pixels.
const TOLERANCE: f64 = 0.25;

/// This caps the lines that stand in for one curve, so a curve with huge coordinates can't stall
/// a fill. A curve across a 4K canvas needs about 150 lines, and a curve bent by more than 2^20
/// pixels (`|p0 − 2c + p1|`) strays beyond [`TOLERANCE`] at the cap.
const MAX_LINES_PER_CURVE: f64 = 1024.0;

/// `Point` is a point in the path's own units, which are device pixels when the path is filled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Point {
    pub(crate) x: f32,
    pub(crate) y: f32,
}

impl Point {
    const ORIGIN: Point = Point { x: 0.0, y: 0.0 };
}

/// `Vertex` is a corner of a flattened path, in `f64` so the fill keeps its precision far from
/// the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Vertex {
    pub(crate) x: f64,
    pub(crate) y: f64,
}

impl Vertex {
    fn lerp(self, to: Vertex, t: f64) -> Vertex {
        Vertex {
            x: self.x + (to.x - self.x) * t,
            y: self.y + (to.y - self.y) * t,
        }
    }
}

impl From<Point> for Vertex {
    fn from(p: Point) -> Vertex {
        Vertex {
            x: p.x.into(),
            y: p.y.into(),
        }
    }
}

impl Sub for Vertex {
    type Output = Vertex;

    fn sub(self, other: Vertex) -> Vertex {
        Vertex {
            x: self.x - other.x,
            y: self.y - other.y,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Command {
    MoveTo(Point),
    LineTo(Point),
    QuadTo(Point, Point),
    Close,
}

/// `Path` is a shape made of contours of lines and quadratic curves.
///
/// A fill closes every contour, so [`Path::close`] matters only where a new contour should start
/// from the old one's first point. A contour that starts without [`Path::move_to`] starts at
/// (0, 0).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    commands: Vec<Command>,
}

impl Path {
    /// `new` gives an empty path.
    pub fn new() -> Path {
        Path::default()
    }

    /// `move_to` starts a new contour at (`x`, `y`).
    pub fn move_to(&mut self, x: f32, y: f32) -> &mut Path {
        self.commands.push(Command::MoveTo(Point { x, y }));
        self
    }

    /// `line_to` adds a straight line to (`x`, `y`).
    pub fn line_to(&mut self, x: f32, y: f32) -> &mut Path {
        self.begin();
        self.commands.push(Command::LineTo(Point { x, y }));
        self
    }

    /// `quad_to` adds a quadratic Bézier curve to (`x`, `y`), pulled toward (`cx`, `cy`).
    pub fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) -> &mut Path {
        self.begin();
        let control = Point { x: cx, y: cy };
        self.commands.push(Command::QuadTo(control, Point { x, y }));
        self
    }

    /// `close` ends the contour with a line back to its first point.
    pub fn close(&mut self) -> &mut Path {
        self.begin();
        self.commands.push(Command::Close);
        self
    }

    /// `map` gives a copy of the path with `f` applied to every point, such as to scale a glyph's
    /// outline from font units to pixels. An affine `f` keeps every curve exact.
    pub fn map(&self, f: impl Fn(f32, f32) -> (f32, f32)) -> Path {
        let map = |p: Point| {
            let (x, y) = f(p.x, p.y);
            Point { x, y }
        };
        let commands = self.commands.iter().map(|command| match *command {
            Command::MoveTo(p) => Command::MoveTo(map(p)),
            Command::LineTo(p) => Command::LineTo(map(p)),
            Command::QuadTo(c, p) => Command::QuadTo(map(c), map(p)),
            Command::Close => Command::Close,
        });
        Path {
            commands: commands.collect(),
        }
    }

    /// `bounds` gives a rectangle that holds every point of the path, control points included,
    /// so it holds every curve too.
    ///
    /// An empty path has no bounds. A path with a point that isn't finite has no bounds either,
    /// and no fill draws such a path. Width and height round outward to hold every point.
    /// If either span cannot fit a finite `f32`, the bounds are `None`, but a fill still uses
    /// the path's original coordinates.
    pub fn bounds(&self) -> Option<Rect> {
        let (min, max) = self.extent()?;
        Some(Rect::new(
            min.x,
            min.y,
            enclosing_span(min.x, max.x)?,
            enclosing_span(min.y, max.y)?,
        ))
    }

    /// `extent` gives the smallest and the largest coordinates of the path, as two corners.
    ///
    /// A fill uses these corners to avoid widening the area when [`Path::bounds`] rounds outward.
    pub(crate) fn extent(&self) -> Option<(Point, Point)> {
        let mut min = Point {
            x: f32::INFINITY,
            y: f32::INFINITY,
        };
        let mut max = Point {
            x: f32::NEG_INFINITY,
            y: f32::NEG_INFINITY,
        };
        for p in self.points() {
            if !(p.x.is_finite() && p.y.is_finite()) {
                return None;
            }
            (min.x, min.y) = (min.x.min(p.x), min.y.min(p.y));
            (max.x, max.y) = (max.x.max(p.x), max.y.max(p.y));
        }
        (min.x <= max.x).then_some((min, max))
    }

    /// `points` gives every point of the path in order, control points included.
    fn points(&self) -> impl Iterator<Item = Point> + '_ {
        let points = self.commands.iter().flat_map(|command| match *command {
            Command::MoveTo(p) | Command::LineTo(p) => [Some(p), None],
            Command::QuadTo(c, p) => [Some(c), Some(p)],
            Command::Close => [None, None],
        });
        points.flatten()
    }

    /// `lines` flattens the path into straight lines and calls `emit` with each one, closing
    /// every contour.
    pub(crate) fn lines(&self, mut emit: impl FnMut(Vertex, Vertex)) {
        let origin = Vertex::from(Point::ORIGIN);
        let (mut start, mut current) = (origin, origin);
        for command in &self.commands {
            match *command {
                Command::MoveTo(p) => {
                    emit(current, start);
                    (start, current) = (p.into(), p.into());
                }
                Command::LineTo(p) => {
                    emit(current, p.into());
                    current = p.into();
                }
                Command::QuadTo(c, p) => {
                    flatten_quad(current, c.into(), p.into(), &mut emit);
                    current = p.into();
                }
                Command::Close => {
                    emit(current, start);
                    current = start;
                }
            }
        }
        emit(current, start);
    }

    /// `begin` starts a contour at (0, 0) when nothing has started one, so the bounds hold the
    /// contour's first point.
    fn begin(&mut self) {
        if self.commands.is_empty() {
            self.commands.push(Command::MoveTo(Point::ORIGIN));
        }
    }
}

/// `enclosing_span` rounds a non-negative span upward and refuses an infinite result.
fn enclosing_span(low: f32, high: f32) -> Option<f32> {
    let span = f64::from(high) - f64::from(low);
    let mut rounded = span as f32;
    // Both endpoint comparisons preserve a tiny extension when the span rounds in `f64`.
    if f64::from(rounded) < span
        || f64::from(low) + f64::from(rounded) < f64::from(high)
        || f64::from(rounded) - f64::from(high) < -f64::from(low)
    {
        rounded = rounded.next_up();
    }
    rounded.is_finite().then_some(rounded)
}

/// `flatten_quad` splits a quadratic curve into lines that stay within [`TOLERANCE`] of the
/// curve.
///
/// The curve's second derivative is the constant `2 (p0 − 2c + p1)`, so over a step `h` of its
/// parameter it strays from the chord by at most `|p0 − 2c + p1| h² / 4`.
fn flatten_quad(p0: Vertex, c: Vertex, p1: Vertex, emit: &mut impl FnMut(Vertex, Vertex)) {
    let bend = (p0.x - 2.0 * c.x + p1.x).hypot(p0.y - 2.0 * c.y + p1.y);
    let steps = (bend / (4.0 * TOLERANCE)).sqrt().ceil();
    // NaN casts to 0, so `max(1)` keeps at least one line.
    let steps = (steps.clamp(1.0, MAX_LINES_PER_CURVE) as u32).max(1);
    let mut from = p0;
    for step in 1..steps {
        let t = f64::from(step) / f64::from(steps);
        let to = p0.lerp(c, t).lerp(c.lerp(p1, t), t);
        emit(from, to);
        from = to;
    }
    emit(from, p1);
}
