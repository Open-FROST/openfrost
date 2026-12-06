//! Finder triple selection, corner ordering and rotation-corrected QR version estimation.

use super::finder_store::compare_candidates;
use super::finder_store::FinderCandidate;
use super::perspective::Point;

const MIN_CANDIDATE_COUNT: usize = 2;
const MAX_TRIPLE_CANDIDATES: usize = 48;
const MAX_TRIPLES: usize = 48;
const MAX_MODULE_RATIO: f64 = 1.5;
const MAX_LEG_RATIO: f64 = 1.5;
const MAX_COS_ANGLE: f64 = 0.45;
const MIN_CROSS_AREA: f64 = 1e-6;
const MIN_DIM_EST: f64 = 17.0;
const MAX_DIM_EST: f64 = 185.0;
const VERSION_FIT_WEIGHT: f64 = 0.05;

/// Three ordered finder patterns forming the top-left, top-right and bottom-left corners.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FinderTriple {
    pub(crate) tl: Point,
    pub(crate) tr: Point,
    pub(crate) bl: Point,
    pub(crate) raw_mod: f64,
    pub(crate) dim_est: f64,
    pub(crate) indices: [usize; 3],
    count_sum: usize,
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

fn pair_compatible(a: FinderCandidate, b: FinderCandidate) -> bool {
    let min_m = a.module_size.min(b.module_size);
    let max_m = a.module_size.max(b.module_size);
    if min_m <= 0.0 || max_m > min_m * MAX_MODULE_RATIO {
        return false;
    }
    let avg_m = 0.5 * (a.module_size + b.module_size);
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let dist_sq = dx * dx + dy * dy;
    let min_d = (MIN_DIM_EST - 7.0) * avg_m * 0.6;
    let max_d = MAX_DIM_EST * 1.5 * avg_m;
    dist_sq >= min_d * min_d && dist_sq <= max_d * max_d
}

fn triple_score(
    abs_cos: f64,
    lu: f64,
    lv: f64,
    min_m: f64,
    max_m: f64,
    raw_mod: f64,
    dim_est: f64,
) -> f64 {
    let v_float = (dim_est - 17.0) / 4.0;
    let v_err = (v_float - v_float.round().clamp(1.0, 40.0)).abs();
    abs_cos + (lu - lv).abs() / (lu + lv) + (max_m - min_m) / raw_mod + VERSION_FIT_WEIGHT * v_err
}

fn estimate_dim(
    tl_c: FinderCandidate,
    tr_c: FinderCandidate,
    bl_c: FinderCandidate,
    lu: f64,
    lv: f64,
) -> Option<f64> {
    let dim = 0.5
        * (lu / axis_corrected_mod(tl_c, tr_c, lu) + lv / axis_corrected_mod(tl_c, bl_c, lv))
        + 7.0;
    (dim.is_finite() && (MIN_DIM_EST..=MAX_DIM_EST).contains(&dim)).then_some(dim)
}

fn build_triple(cands: [FinderCandidate; 3], indices: [usize; 3]) -> Option<FinderTriple> {
    let [a, b, c] = cands;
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
    let dim_est = estimate_dim(tl_c, tr_c, bl_c, lu, lv)?;
    let raw_mod = (tl_c.module_size + tr_c.module_size + bl_c.module_size) / 3.0;
    let score = triple_score(abs_cos, lu, lv, min_m, max_m, raw_mod, dim_est);
    let count_sum = a.count.saturating_add(b.count).saturating_add(c.count);
    Some(FinderTriple {
        tl,
        tr,
        bl,
        raw_mod,
        dim_est,
        indices,
        count_sum,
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
    best.sort_by(compare_candidates);
    best.truncate(MAX_TRIPLE_CANDIDATES);
    best
}

/// Filters the top 48 candidates seen at least twice and returns the best 48 near-right triples.
/// Also returns the pool length so callers can track decoded finder indices.
pub(crate) fn select_triples(candidates: &[FinderCandidate]) -> (usize, Vec<FinderTriple>) {
    let best = rank_candidates(candidates);
    let mut triples = Vec::new();
    for i in 0..best.len() {
        for j in (i + 1)..best.len() {
            if !pair_compatible(best[i], best[j]) {
                continue;
            }
            for k in (j + 1)..best.len() {
                if !pair_compatible(best[i], best[k]) || !pair_compatible(best[j], best[k]) {
                    continue;
                }
                if let Some(triple) = build_triple([best[i], best[j], best[k]], [i, j, k]) {
                    triples.push(triple);
                }
            }
        }
    }
    triples.sort_by(|a, b| {
        a.score
            .total_cmp(&b.score)
            .then_with(|| b.count_sum.cmp(&a.count_sum))
            .then_with(|| a.dim_est.total_cmp(&b.dim_est))
    });
    triples.truncate(MAX_TRIPLES);
    (best.len(), triples)
}

/// Snaps `triple.dim_est` to valid `4v + 17` QR dimensions (`v` in `1..=40`). Adds the second
/// closest version when the estimate sits near a midpoint.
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
