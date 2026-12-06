//! Bounded local search for the bottom-right alignment pattern of QR versions 2 through 40.

use super::binarize::BinaryImage;
use super::budget::ReadBudget;
use super::perspective::Point;
use super::triples::FinderTriple;

const MAX_ALIGN_RADIUS: usize = 128;
const SEARCH_RADII_MULT: [f64; 3] = [3.0, 7.0, 14.0];
const MIN_TEMPLATE_MATCHES: u8 = 20;
const TEMPLATE_MODULES: usize = 25;

#[derive(Clone, Copy)]
struct AlignBasis {
    est: Point,
    ux: f64,
    uy: f64,
    vx: f64,
    vy: f64,
    exp_mod: f64,
}

fn run_fits_mod(run: usize, exp_mod: f64) -> bool {
    let r = run as f64;
    r >= (exp_mod * 0.35).max(0.5) && r <= (exp_mod * 2.0).max(2.0)
}

fn runs_agree(r1: usize, r2: usize, r3: usize, exp_mod: f64) -> bool {
    if !run_fits_mod(r1, exp_mod) || !run_fits_mod(r2, exp_mod) || !run_fits_mod(r3, exp_mod) {
        return false;
    }
    r1.max(r2).max(r3) <= r1.min(r2).min(r3) * 2 + 1
}

fn walk_max_len(exp_mod: f64) -> usize {
    ((exp_mod * 2.3).ceil() as usize).max(3)
}

/// Upper bound on the pixels one candidate hit reads: two cross-checks of four walks, each walk
/// reading at most `max_len + 2` pixels, two wall pixels each, then the 5x5 template.
fn hit_cost(exp_mod: f64) -> usize {
    let walk = walk_max_len(exp_mod).saturating_add(2);
    walk.saturating_mul(8)
        .saturating_add(4)
        .saturating_add(TEMPLATE_MODULES)
}

fn walk(
    img: &BinaryImage,
    mut pos: isize,
    fixed: usize,
    step: isize,
    vertical: bool,
    want_dark: bool,
    max_len: usize,
) -> Option<(usize, isize)> {
    let limit = (if vertical { img.height } else { img.width }) as isize;
    let mut len = 0usize;
    while pos >= 0 && pos < limit && len <= max_len {
        let dark = if vertical {
            img.is_dark(fixed, pos as usize)
        } else {
            img.is_dark(pos as usize, fixed)
        };
        if dark != want_dark {
            break;
        }
        len += 1;
        pos += step;
    }
    (len > 0 && len <= max_len).then_some((len, pos))
}

fn has_dark_wall(img: &BinaryImage, pos: isize, fixed: usize, vertical: bool) -> bool {
    let limit = (if vertical { img.height } else { img.width }) as isize;
    if pos < 0 || pos >= limit {
        return false;
    }
    if vertical {
        img.is_dark(fixed, pos as usize)
    } else {
        img.is_dark(pos as usize, fixed)
    }
}

fn cross_check_align(
    img: &BinaryImage,
    start: usize,
    fixed: usize,
    vertical: bool,
    exp_mod: f64,
) -> Option<f64> {
    let max_len = walk_max_len(exp_mod);
    let s = start as isize;
    let (up_c, p) = walk(img, s, fixed, -1, vertical, true, max_len)?;
    let (r1, p) = walk(img, p, fixed, -1, vertical, false, max_len)?;
    if !has_dark_wall(img, p, fixed, vertical) {
        return None;
    }
    let (dn_c, q) = walk(img, s + 1, fixed, 1, vertical, true, max_len).unwrap_or((0, s + 1));
    let r2 = up_c + dn_c;
    let (r3, end) = walk(img, q, fixed, 1, vertical, false, max_len)?;
    if !has_dark_wall(img, end, fixed, vertical) || !runs_agree(r1, r2, r3, exp_mod) {
        return None;
    }
    Some(end as f64 - r3 as f64 - r2 as f64 * 0.5)
}

/// Checks all 25 modules of a 5x5 alignment pattern along the estimated QR grid axes.
/// This stops random data modules inside wide keystone windows from matching as alignments.
fn verify_5x5(img: &BinaryImage, pt: Point, basis: AlignBasis) -> bool {
    let mut matches = 0u8;
    for dy in -2i32..=2 {
        for dx in -2i32..=2 {
            let sx = pt.x + f64::from(dx) * basis.ux + f64::from(dy) * basis.vx;
            let sy = pt.y + f64::from(dx) * basis.uy + f64::from(dy) * basis.vy;
            if !sx.is_finite()
                || !sy.is_finite()
                || sx < 0.0
                || sy < 0.0
                || sx >= img.width as f64
                || sy >= img.height as f64
            {
                return false;
            }
            let want_dark = dx.abs().max(dy.abs()) != 1;
            if img.is_dark(sx as usize, sy as usize) == want_dark {
                matches += 1;
            }
        }
    }
    matches >= MIN_TEMPLATE_MATCHES
}

fn check_align_hit(
    img: &BinaryImage,
    end_r3: usize,
    y: usize,
    runs: [usize; 3],
    basis: AlignBasis,
) -> Option<Point> {
    if !runs_agree(runs[0], runs[1], runs[2], basis.exp_mod) {
        return None;
    }
    let cx_est = end_r3 as f64 - runs[2] as f64 - runs[1] as f64 * 0.5;
    if !cx_est.is_finite() || cx_est < 0.0 || cx_est >= img.width as f64 {
        return None;
    }
    let cx_int = cx_est as usize;
    let cy = cross_check_align(img, y, cx_int, true, basis.exp_mod)?;
    if !cy.is_finite() || cy < 0.0 || cy >= img.height as f64 {
        return None;
    }
    let cx = cross_check_align(img, cx_int, cy as usize, false, basis.exp_mod)?;
    let pt = Point::new(cx, cy);
    verify_5x5(img, pt, basis).then_some(pt)
}

fn scan_window_row(
    img: &BinaryImage,
    y: usize,
    x_span: (usize, usize),
    basis: AlignBasis,
    best: &mut Option<(f64, Point)>,
    budget: &mut ReadBudget,
) {
    let (mut r1, mut r2, mut r3) = (0usize, 0usize, 0usize);
    let (mut cur_dark, mut cur_len) = (img.is_dark(x_span.0, y), 0usize);
    for x in x_span.0..x_span.1 {
        let dark = img.is_dark(x, y);
        if dark == cur_dark {
            cur_len += 1;
            continue;
        }
        // A dark pixel ending a light run completes dark(r1) light(r2) dark(r3) light(cur_len) dark.
        if !cur_dark && r1 > 0 && r2 > 0 && r3 > 0 {
            if !budget.take_align(hit_cost(basis.exp_mod)) {
                return;
            }
            if let Some(pt) = check_align_hit(img, x, y, [r2, r3, cur_len], basis) {
                let d = pt.dist_sq(basis.est);
                if best.is_none_or(|(bd, _)| d < bd) {
                    *best = Some((d, pt));
                }
            }
        }
        (r1, r2, r3) = (r2, r3, cur_len);
        (cur_dark, cur_len) = (dark, 1);
    }
}

fn search_window(
    img: &BinaryImage,
    basis: AlignBasis,
    radius: usize,
    budget: &mut ReadBudget,
) -> Option<Point> {
    if !basis.est.is_finite() || basis.est.x < 0.0 || basis.est.y < 0.0 {
        return None;
    }
    let cx = (basis.est.x as usize).min(img.width.saturating_sub(1));
    let cy = (basis.est.y as usize).min(img.height.saturating_sub(1));
    let x0 = cx.saturating_sub(radius);
    let x1 = (cx + radius + 1).min(img.width);
    let y0 = cy.saturating_sub(radius);
    let y1 = (cy + radius + 1).min(img.height);
    if x1 <= x0 + 4 || y1 <= y0 + 4 {
        return None;
    }
    let mut best: Option<(f64, Point)> = None;
    for y in y0..y1 {
        // Charge each row before reading it, so a refused budget stops the search at once.
        if !budget.take_align(x1 - x0) {
            break;
        }
        scan_window_row(img, y, (x0, x1), basis, &mut best, budget);
    }
    best.map(|(_, pt)| pt)
}

fn build_basis(triple: &FinderTriple, dim: usize) -> AlignBasis {
    let span = dim as f64 - 7.0;
    let frac = (dim as f64 - 10.0) / span;
    let (dx_u, dy_u) = (triple.tr.x - triple.tl.x, triple.tr.y - triple.tl.y);
    let (dx_v, dy_v) = (triple.bl.x - triple.tl.x, triple.bl.y - triple.tl.y);
    AlignBasis {
        est: Point::new(
            triple.tl.x + frac * (dx_u + dx_v),
            triple.tl.y + frac * (dy_u + dy_v),
        ),
        ux: dx_u / span,
        uy: dy_u / span,
        vx: dx_v / span,
        vy: dy_v / span,
        exp_mod: triple.raw_mod,
    }
}

/// Searches bounded windows around the predicted bottom-right alignment pattern for `dim >= 25`.
/// Every row and every candidate hit draws on `budget`. Once that budget runs out, the search
/// returns its best point so far, and later searches find nothing.
pub(crate) fn find_alignment(
    img: &BinaryImage,
    triple: &FinderTriple,
    dim: usize,
    budget: &mut ReadBudget,
) -> Option<Point> {
    if dim < 25 {
        return None;
    }
    let basis = build_basis(triple, dim);
    if !basis.est.is_finite() {
        return None;
    }
    for mult in SEARCH_RADII_MULT {
        let radius = ((triple.raw_mod * mult).ceil() as usize).clamp(4, MAX_ALIGN_RADIUS);
        if let Some(found) = search_window(img, basis, radius, budget) {
            return Some(found);
        }
    }
    None
}
