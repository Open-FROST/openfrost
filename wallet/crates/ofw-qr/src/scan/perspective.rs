//! 2D perspective homography in `f64` and bounded QR module grid sampling.

use super::binarize::BinaryImage;

const MIN_DET: f64 = 1e-12;

/// Maximum full grids sampled during one `scan::read` call across both passes.
pub(crate) const MAX_FULL_GRIDS_PER_READ: usize = 24;
/// Maximum homography point projections during one `scan::read` call across both passes.
pub(crate) const MAX_SAMPLE_POINTS_PER_READ: usize = 1_000_000;

const MAJORITY_OFFSETS: [(f64, f64); 5] = [
    (0.0, 0.0),
    (-0.22, -0.22),
    (0.22, -0.22),
    (-0.22, 0.22),
    (0.22, 0.22),
];

/// Shared per-call sampling budget enforced across both primary and despeckle passes.
pub(crate) struct ReadBudget {
    full_grids: usize,
    sample_points: usize,
    exhausted: bool,
}

impl ReadBudget {
    pub(crate) fn new() -> Self {
        Self {
            full_grids: 0,
            sample_points: 0,
            exhausted: false,
        }
    }

    pub(crate) fn exhausted(&self) -> bool {
        self.exhausted
    }

    pub(crate) fn take_point(&mut self) -> bool {
        if self.sample_points >= MAX_SAMPLE_POINTS_PER_READ {
            self.exhausted = true;
            return false;
        }
        self.sample_points += 1;
        true
    }

    pub(crate) fn take_grid(&mut self) -> bool {
        if self.full_grids >= MAX_FULL_GRIDS_PER_READ {
            self.exhausted = true;
            return false;
        }
        self.full_grids += 1;
        true
    }

    #[cfg(test)]
    pub(crate) fn stats(&self) -> (usize, usize, bool) {
        (self.full_grids, self.sample_points, self.exhausted)
    }
}

/// A 2D point in continuous module or pixel coordinates.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Point {
    pub(crate) x: f64,
    pub(crate) y: f64,
}

impl Point {
    pub(crate) fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub(crate) fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    pub(crate) fn dist(self, other: Self) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }

    pub(crate) fn dist_sq(self, other: Self) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        dx * dx + dy * dy
    }
}

/// A 3x3 projective transform mapping QR module coordinates to image coordinates.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Perspective {
    m: [f64; 9],
}

impl Perspective {
    fn checked(m: [f64; 9]) -> Option<Self> {
        m.iter().all(|v| v.is_finite()).then_some(Self { m })
    }

    fn affine_from_quad(p0: Point, p1: Point, p2: Point) -> Option<Self> {
        Self::checked([
            p1.x - p0.x,
            p2.x - p1.x,
            p0.x,
            p1.y - p0.y,
            p2.y - p1.y,
            p0.y,
            0.0,
            0.0,
            1.0,
        ])
    }

    fn square_to_quad(p: [Point; 4]) -> Option<Self> {
        if !p.iter().all(|pt| pt.is_finite()) {
            return None;
        }
        let [p0, p1, p2, p3] = p;
        let dx3 = p0.x - p1.x + p2.x - p3.x;
        let dy3 = p0.y - p1.y + p2.y - p3.y;
        if dx3.abs() < MIN_DET && dy3.abs() < MIN_DET {
            return Self::affine_from_quad(p0, p1, p2);
        }
        let (dx1, dx2) = (p1.x - p2.x, p3.x - p2.x);
        let (dy1, dy2) = (p1.y - p2.y, p3.y - p2.y);
        let denom = dx1 * dy2 - dx2 * dy1;
        if !denom.is_finite() || denom.abs() < MIN_DET {
            return None;
        }
        let a31 = (dx3 * dy2 - dx2 * dy3) / denom;
        let a32 = (dx1 * dy3 - dx3 * dy1) / denom;
        Self::checked([
            p1.x - p0.x + a31 * p1.x,
            p3.x - p0.x + a32 * p3.x,
            p0.x,
            p1.y - p0.y + a31 * p1.y,
            p3.y - p0.y + a32 * p3.y,
            p0.y,
            a31,
            a32,
            1.0,
        ])
    }

    fn adjoint(&self) -> Option<Self> {
        let m = &self.m;
        Self::checked([
            m[4] * m[8] - m[5] * m[7],
            m[2] * m[7] - m[1] * m[8],
            m[1] * m[5] - m[2] * m[4],
            m[5] * m[6] - m[3] * m[8],
            m[0] * m[8] - m[2] * m[6],
            m[2] * m[3] - m[0] * m[5],
            m[3] * m[7] - m[4] * m[6],
            m[1] * m[6] - m[0] * m[7],
            m[0] * m[4] - m[1] * m[3],
        ])
    }

    fn mul(&self, rhs: &Self) -> Option<Self> {
        let mut out = [0.0f64; 9];
        for r in 0..3 {
            for c in 0..3 {
                out[r * 3 + c] = self.m[r * 3] * rhs.m[c]
                    + self.m[r * 3 + 1] * rhs.m[3 + c]
                    + self.m[r * 3 + 2] * rhs.m[6 + c];
            }
        }
        Self::checked(out)
    }

    /// Builds a perspective transform mapping `src[i]` to `dst[i]`, refusing degenerate or
    /// non-finite transforms.
    pub(crate) fn quad_to_quad(src: [Point; 4], dst: [Point; 4]) -> Option<Self> {
        let to_sq = Self::square_to_quad(src)?.adjoint()?;
        let from_sq = Self::square_to_quad(dst)?;
        from_sq.mul(&to_sq)
    }

    /// Projects module coordinate `(u, v)` into pixel space.
    pub(crate) fn map(&self, u: f64, v: f64) -> Option<Point> {
        let m = &self.m;
        let w = m[6] * u + m[7] * v + m[8];
        if !w.is_finite() || w.abs() < MIN_DET {
            return None;
        }
        let x = (m[0] * u + m[1] * v + m[2]) / w;
        let y = (m[3] * u + m[4] * v + m[5]) / w;
        let pt = Point::new(x, y);
        pt.is_finite().then_some(pt)
    }

    pub(crate) fn sample_point(
        &self,
        img: &BinaryImage,
        u: f64,
        v: f64,
        budget: &mut ReadBudget,
    ) -> Option<bool> {
        if !budget.take_point() {
            return None;
        }
        let pt = self.map(u, v)?;
        if pt.x < 0.0 || pt.y < 0.0 || pt.x >= img.width as f64 || pt.y >= img.height as f64 {
            return None;
        }
        Some(img.is_dark(pt.x as usize, pt.y as usize))
    }

    /// Samples one QR module at `(mx, my)` using either its centre or a 5-point inner majority.
    pub(crate) fn sample_module(
        &self,
        img: &BinaryImage,
        mx: usize,
        my: usize,
        majority: bool,
        budget: &mut ReadBudget,
    ) -> Option<bool> {
        let (cx, cy) = (mx as f64 + 0.5, my as f64 + 0.5);
        if !majority {
            return self.sample_point(img, cx, cy, budget);
        }
        let mut dark_votes = 0u8;
        for (du, dv) in MAJORITY_OFFSETS {
            dark_votes += u8::from(self.sample_point(img, cx + du, cy + dv, budget)?);
        }
        Some(dark_votes >= 3)
    }

    /// Samples a `dim x dim` QR grid within `budget`, failing on any out-of-frame sample.
    pub(crate) fn sample_grid(
        &self,
        img: &BinaryImage,
        dim: usize,
        majority: bool,
        budget: &mut ReadBudget,
    ) -> Option<Vec<bool>> {
        if !budget.take_grid() {
            return None;
        }
        let mut grid = Vec::with_capacity(dim.checked_mul(dim)?);
        for my in 0..dim {
            for mx in 0..dim {
                grid.push(self.sample_module(img, mx, my, majority, budget)?);
            }
        }
        Some(grid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quad_to_quad_maps_corners_and_refuses_non_finite() {
        let src = [
            Point::new(3.5, 3.5),
            Point::new(17.5, 3.5),
            Point::new(17.5, 17.5),
            Point::new(3.5, 17.5),
        ];
        let dst = [
            Point::new(20.0, 10.0),
            Point::new(90.0, 20.0),
            Point::new(82.0, 95.0),
            Point::new(12.0, 88.0),
        ];
        let xf = Perspective::quad_to_quad(src, dst).unwrap();
        for (s, d) in src.into_iter().zip(dst) {
            let mapped = xf.map(s.x, s.y).unwrap();
            assert!(mapped.dist(d) < 1e-9);
        }

        let mut bad = dst;
        bad[0].x = f64::NAN;
        assert!(Perspective::quad_to_quad(src, bad).is_none());
    }
}
