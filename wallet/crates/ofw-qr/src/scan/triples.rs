//! Finder triple selection, corner ordering and rotation-corrected QR version estimation.

use super::finder::FinderCandidate;
use super::perspective::Point;

const MIN_CANDIDATE_COUNT: usize = 2;
const MAX_TRIPLE_CANDIDATES: usize = 12;
const MAX_TRIPLES: usize = 8;
const MAX_MODULE_RATIO: f64 = 1.5;
const MAX_LEG_RATIO: f64 = 1.5;
const MAX_COS_ANGLE: f64 = 0.45;
const MIN_CROSS_AREA: f64 = 1e-6;
const MIN_DIM_EST: f64 = 17.0;
const MAX_DIM_EST: f64 = 185.0;

/// Three ordered finder patterns forming the top-left, top-right and bottom-left corners.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FinderTriple {
    pub(crate) tl: Point,
    pub(crate) tr: Point,
    pub(crate) bl: Point,
    pub(crate) raw_mod: f64,
    pub(crate) dim_est: f64,
    score: f64,
}

fn order_corners(
    a: FinderCandidate,
    b: FinderCandidate,
    c: FinderCandidate,
) -> [FinderCandidate; 3] {
    let pa = Point::new(a.x, a.y);
    let pb = Point::new(b.x, b.y);
    let pc = Point::new(c.x, c.y);
    let d_bc = pb.dist_sq(pc);
    let d_ca = pc.dist_sq(pa);
    let d_ab = pa.dist_sq(pb);
    // The top-left corner sits opposite the hypotenuse (longest side).
    let (tl, p1, p2) = if d_bc >= d_ca && d_bc >= d_ab {
        (a, b, c)
    } else if d_ca >= d_ab {
        (b, c, a)
    } else {
        (c, a, b)
    };
    let cross = (p1.x - tl.x) * (p2.y - tl.y) - (p1.y - tl.y) * (p2.x - tl.x);
    if cross >= 0.0 {
        [tl, p1, p2]
    } else {
        [tl, p2, p1]
    }
}

/// Computes the projective module size along leg `a -> b`. Under perspective projection, the
/// average chord scale equals the geometric mean of the directional endpoint scales.
fn axis_corrected_mod(a: FinderCandidate, b: FinderCandidate, dist: f64) -> f64 {
    let ax = (b.x - a.x).abs() / dist;
    let ay = (b.y - a.y).abs() / dist;
    let rot = ax.max(ay);
    let ma = (ax * ax * a.mod_x + ay * ay * a.mod_y) * rot;
    let mb = (ax * ax * b.mod_x + ay * ay * b.mod_y) * rot;
    (ma * mb).sqrt()
}

fn check_right_angle(tl: Point, tr: Point, bl: Point) -> Option<(f64, f64, f64)> {
    let (lu, lv) = (tl.dist(tr), tl.dist(bl));
    if lu <= 0.0 || lv <= 0.0 || lu.max(lv) > lu.min(lv) * MAX_LEG_RATIO {
        return None;
    }
    let dot = (tr.x - tl.x) * (bl.x - tl.x) + (tr.y - tl.y) * (bl.y - tl.y);
    let cross = (tr.x - tl.x) * (bl.y - tl.y) - (tr.y - tl.y) * (bl.x - tl.x);
    let cos_angle = dot / (lu * lv);
    if !cos_angle.is_finite() || cos_angle.abs() > MAX_COS_ANGLE || cross.abs() < MIN_CROSS_AREA {
        return None;
    }
    Some((lu, lv, cos_angle.abs()))
}

fn build_triple(
    a: FinderCandidate,
    b: FinderCandidate,
    c: FinderCandidate,
) -> Option<FinderTriple> {
    let min_m = a.module_size.min(b.module_size).min(c.module_size);
    let max_m = a.module_size.max(b.module_size).max(c.module_size);
    if min_m <= 0.0 || max_m > min_m * MAX_MODULE_RATIO {
        return None;
    }
    let [tl_c, tr_c, bl_c] = order_corners(a, b, c);
    let (tl, tr, bl) = (
        Point::new(tl_c.x, tl_c.y),
        Point::new(tr_c.x, tr_c.y),
        Point::new(bl_c.x, bl_c.y),
    );
    let (lu, lv, abs_cos) = check_right_angle(tl, tr, bl)?;
    let dim_est = 0.5
        * (lu / axis_corrected_mod(tl_c, tr_c, lu) + lv / axis_corrected_mod(tl_c, bl_c, lv))
        + 7.0;
    if !dim_est.is_finite() || !(MIN_DIM_EST..=MAX_DIM_EST).contains(&dim_est) {
        return None;
    }
    let raw_mod = (tl_c.module_size + tr_c.module_size + bl_c.module_size) / 3.0;
    let score = abs_cos + (lu - lv).abs() / (lu + lv) + (max_m - min_m) / raw_mod;
    Some(FinderTriple {
        tl,
        tr,
        bl,
        raw_mod,
        dim_est,
        score,
    })
}

fn rank_candidates(candidates: &[FinderCandidate]) -> Vec<FinderCandidate> {
    let mut best: Vec<FinderCandidate> = candidates
        .iter()
        .copied()
        .filter(|c| {
            c.count >= MIN_CANDIDATE_COUNT && c.module_size.is_finite() && c.module_size > 0.0
        })
        .collect();
    best.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| b.module_size.total_cmp(&a.module_size))
            .then_with(|| a.y.total_cmp(&b.y))
            .then_with(|| a.x.total_cmp(&b.x))
    });
    best.truncate(MAX_TRIPLE_CANDIDATES);
    best
}

/// Filters the top 12 candidates seen at least twice and returns the best 8 near-right triples.
pub(crate) fn select_triples(candidates: &[FinderCandidate]) -> Vec<FinderTriple> {
    let best = rank_candidates(candidates);
    let mut triples = Vec::new();
    for i in 0..best.len() {
        for j in (i + 1)..best.len() {
            for k in (j + 1)..best.len() {
                if let Some(triple) = build_triple(best[i], best[j], best[k]) {
                    triples.push(triple);
                }
            }
        }
    }
    triples.sort_by(|a, b| a.score.total_cmp(&b.score));
    triples.truncate(MAX_TRIPLES);
    triples
}

/// Snaps `triple.dim_est` to valid `4v + 17` QR dimensions (`v` in `1..=40`), adding the second
/// closest version when the estimate sits close to a midpoint.
pub(crate) fn candidate_versions(triple: &FinderTriple) -> Vec<u8> {
    let v_float = (triple.dim_est - 17.0) / 4.0;
    if !v_float.is_finite() {
        return Vec::new();
    }
    let primary = v_float.round().clamp(1.0, 40.0) as u8;
    let mut versions = vec![primary];
    let diff = v_float - f64::from(primary);
    if diff.abs() > 0.2 {
        let neighbor = if diff > 0.0 {
            primary.saturating_add(1)
        } else {
            primary.saturating_sub(1)
        };
        if (1..=40).contains(&neighbor) && neighbor != primary {
            versions.push(neighbor);
        }
    }
    versions
}
