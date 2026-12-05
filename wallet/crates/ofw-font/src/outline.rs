//! This module holds a glyph's outline as TrueType stores it, moves it by a [`Transform`], and
//! turns it into a [`Path`].

use crate::raster::Path;

/// `Point` is one point of a contour, in font units, either on the curve or a control point off
/// the curve.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Point {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) on: bool,
}

fn midpoint(a: Point, b: Point) -> Point {
    let (x, y) = ((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
    Point { x, y, on: true }
}

/// `Outline` holds a glyph's contours in font units, with y pointing up, as TrueType stores
/// outlines. Each contour is a run of points on and off the curve.
#[derive(Clone, Debug, Default)]
pub(crate) struct Outline {
    pub(crate) points: Vec<Point>,
    /// Each contour ends one past its last point.
    pub(crate) ends: Vec<usize>,
}

impl Outline {
    /// `bounds` gives the smallest box around every point as `[left, bottom, right, top]`, or
    /// nothing for an empty outline. A quadratic curve stays inside its points, so the box
    /// holds the whole outline.
    pub(crate) fn bounds(&self) -> Option<[f32; 4]> {
        let first = self.points.first()?;
        let start = [first.x, first.y, first.x, first.y];
        Some(
            self.points
                .iter()
                .fold(start, |[left, bottom, right, top], p| {
                    [left.min(p.x), bottom.min(p.y), right.max(p.x), top.max(p.y)]
                }),
        )
    }

    /// `travel` gives how far a pen moves along every contour's control polygon, with x and y
    /// counted apart, in font units. A curve never travels further than its control polygon,
    /// so the travel bounds the work of filling the outline.
    pub(crate) fn travel(&self) -> f32 {
        let mut travel = 0.0;
        let mut start = 0;
        for &end in &self.ends {
            let points = self.points.get(start..end).unwrap_or_default();
            let closing = points.last().zip(points.first());
            let edges = points.iter().zip(points.iter().skip(1)).chain(closing);
            for (a, b) in edges {
                travel += (b.x - a.x).abs() + (b.y - a.y).abs();
            }
            start = end;
        }
        travel
    }

    /// `shift` moves every point from index `from` on by `(dx, dy)`.
    pub(crate) fn shift(&mut self, from: usize, dx: f32, dy: f32) {
        for point in self.points.iter_mut().skip(from) {
            point.x += dx;
            point.y += dy;
        }
    }

    /// `to_path` turns the contours into a path, with each point moved by `place`.
    pub(crate) fn to_path(&self, place: impl Fn(f32, f32) -> (f32, f32)) -> Path {
        let mut path = Path::new();
        let mut start = 0;
        for &end in &self.ends {
            if let Some(points) = self.points.get(start..end) {
                contour(points, &place, &mut path);
            }
            start = end;
        }
        path
    }
}

/// `contour` draws one contour. TrueType implies an on-curve point halfway between two
/// off-curve points, and a contour may start on an off-curve point.
fn contour(points: &[Point], place: &impl Fn(f32, f32) -> (f32, f32), path: &mut Path) {
    let (Some(&first), Some(&last)) = (points.first(), points.last()) else {
        return;
    };
    let (start, rest) = match (first.on, last.on) {
        (true, _) => (first, &points[1..]),
        (false, true) => (last, &points[..points.len() - 1]),
        (false, false) => (midpoint(last, first), points),
    };
    let at = |point: Point| place(point.x, point.y);
    let (x, y) = at(start);
    path.move_to(x, y);
    let mut control: Option<Point> = None;
    for &point in rest.iter().chain([start].iter()) {
        let end = match (control, point.on) {
            (_, true) => Some(point),
            (None, false) => None,
            (Some(control), false) => Some(midpoint(control, point)),
        };
        match (control, end) {
            (Some(control), Some(end)) => {
                let ((cx, cy), (x, y)) = (at(control), at(end));
                path.quad_to(cx, cy, x, y);
            }
            (None, Some(end)) => {
                let (x, y) = at(end);
                path.line_to(x, y);
            }
            (_, None) => {}
        }
        control = (!point.on).then_some(point);
    }
    path.close();
}

/// `Transform` maps a component's points into its parent glyph, as x' = a·x + c·y + e and
/// y' = b·x + d·y + f.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Transform {
    pub(crate) a: f32,
    pub(crate) b: f32,
    pub(crate) c: f32,
    pub(crate) d: f32,
    pub(crate) e: f32,
    pub(crate) f: f32,
}

impl Transform {
    pub(crate) const IDENTITY: Transform = Transform {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    pub(crate) fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        )
    }

    /// `after` gives the transform that applies `inner` first and this transform second.
    pub(crate) fn after(&self, inner: Transform) -> Transform {
        let (e, f) = self.apply(inner.e, inner.f);
        Transform {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            e,
            f,
        }
    }
}
