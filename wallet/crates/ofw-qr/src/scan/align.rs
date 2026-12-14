//! This module searches local windows for the bottom-right alignment pattern of QR versions 2
//! through 40.

use super::align_check::{check_align_hit, hit_cost, runs_agree, AlignBasis, Reader};
use super::binarize::BinaryImage;
use super::budget::ReadBudget;
use super::perspective::Point;
use super::triples::FinderTriple;

const MAX_ALIGN_RADIUS: usize = 128;
const SEARCH_RADII_MULT: [f64; 3] = [3.0, 7.0, 14.0];

/// Checks one row hit and keeps the point nearest the estimate. It reserves the hit's upper-bound
/// cost first and refunds the reads the check didn't make. It returns false once the budget
/// refuses.
fn check_hit_within_budget(
    reader: &mut Reader<'_>,
    end_r3: usize,
    y: usize,
    runs: [usize; 3],
    basis: AlignBasis,
    best: &mut Option<(f64, Point)>,
    budget: &mut ReadBudget,
) -> bool {
    let bound = hit_cost(basis.exp_mod);
    if !budget.take_align(bound) {
        return false;
    }
    let before = reader.reads;
    let found = check_align_hit(reader, end_r3, y, runs, basis);
    budget.refund_align(bound.saturating_sub(reader.reads - before));
    if let Some(pt) = found {
        let d = pt.dist_sq(basis.est);
        if best.is_none_or(|(bd, _)| d < bd) {
            *best = Some((d, pt));
        }
    }
    true
}

/// Scans one window row, reading each pixel once. It returns false once the budget refuses.
fn scan_window_row(
    reader: &mut Reader<'_>,
    y: usize,
    x_span: (usize, usize),
    basis: AlignBasis,
    best: &mut Option<(f64, Point)>,
    budget: &mut ReadBudget,
) -> bool {
    let (mut r1, mut r2, mut r3) = (0usize, 0usize, 0usize);
    let (mut cur_dark, mut cur_len) = (false, 0usize);
    for x in x_span.0..x_span.1 {
        let dark = reader.is_dark(x, y);
        if cur_len == 0 || dark == cur_dark {
            (cur_dark, cur_len) = (dark, cur_len + 1);
            continue;
        }
        // A dark pixel ending a light run completes dark(r1) light(r2) dark(r3) light(cur_len) dark.
        // Runs that don't fit the module size read nothing past the row, so they draw no budget.
        if !cur_dark
            && r1 > 0
            && runs_agree(r2, r3, cur_len, basis.exp_mod)
            && !check_hit_within_budget(reader, x, y, [r2, r3, cur_len], basis, best, budget)
        {
            return false;
        }
        (r1, r2, r3) = (r2, r3, cur_len);
        (cur_dark, cur_len) = (dark, 1);
    }
    true
}

fn search_window(
    reader: &mut Reader<'_>,
    basis: AlignBasis,
    radius: usize,
    budget: &mut ReadBudget,
) -> Option<Point> {
    if !basis.est.is_finite() || basis.est.x < 0.0 || basis.est.y < 0.0 {
        return None;
    }
    let cx = (basis.est.x as usize).min(reader.width().saturating_sub(1));
    let cy = (basis.est.y as usize).min(reader.height().saturating_sub(1));
    let x0 = cx.saturating_sub(radius);
    let x1 = (cx + radius + 1).min(reader.width());
    let y0 = cy.saturating_sub(radius);
    let y1 = (cy + radius + 1).min(reader.height());
    if x1 <= x0 + 4 || y1 <= y0 + 4 {
        return None;
    }
    let mut best: Option<(f64, Point)> = None;
    for y in y0..y1 {
        // Charge each row before reading it, so a refused budget stops the search at once.
        if !budget.take_align(x1 - x0)
            || !scan_window_row(reader, y, (x0, x1), basis, &mut best, budget)
        {
            break;
        }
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
/// Each window row and each candidate hit reserves its reads from `budget` before reading, and a
/// hit refunds the reads it didn't make. Once that budget refuses, the search returns its best
/// point so far, and later searches find nothing.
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
    let mut reader = Reader { img, reads: 0 };
    let found = SEARCH_RADII_MULT.iter().find_map(|&mult| {
        let radius = ((triple.raw_mod * mult).ceil() as usize).clamp(4, MAX_ALIGN_RADIUS);
        search_window(&mut reader, basis, radius, budget)
    });
    #[cfg(test)]
    budget.note_align_reads(reader.reads);
    found
}
