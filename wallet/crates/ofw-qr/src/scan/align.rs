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

/// Reads binary pixels for one alignment search and counts each read, so the budget can charge
/// the reads a candidate check really makes.
struct Reader<'a> {
    img: &'a BinaryImage,
    reads: usize,
}

impl Reader<'_> {
    fn is_dark(&mut self, x: usize, y: usize) -> bool {
        self.reads += 1;
        self.img.is_dark(x, y)
    }

    fn width(&self) -> usize {
        self.img.width
    }

    fn height(&self) -> usize {
        self.img.height
    }

    /// Returns the image length along a vertical or horizontal walk.
    fn axis_limit(&self, vertical: bool) -> isize {
        (if vertical {
            self.height()
        } else {
            self.width()
        }) as isize
    }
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

fn read_axis(reader: &mut Reader<'_>, pos: usize, fixed: usize, vertical: bool) -> bool {
    if vertical {
        reader.is_dark(fixed, pos)
    } else {
        reader.is_dark(pos, fixed)
    }
}

fn walk(
    reader: &mut Reader<'_>,
    mut pos: isize,
    fixed: usize,
    step: isize,
    vertical: bool,
    want_dark: bool,
    max_len: usize,
) -> Option<(usize, isize)> {
    let limit = reader.axis_limit(vertical);
    let mut len = 0usize;
    while pos >= 0 && pos < limit && len <= max_len {
        if read_axis(reader, pos as usize, fixed, vertical) != want_dark {
            break;
        }
        len += 1;
        pos += step;
    }
    (len > 0 && len <= max_len).then_some((len, pos))
}

fn has_dark_wall(reader: &mut Reader<'_>, pos: isize, fixed: usize, vertical: bool) -> bool {
    let limit = reader.axis_limit(vertical);
    pos >= 0 && pos < limit && read_axis(reader, pos as usize, fixed, vertical)
}

fn cross_check_align(
    reader: &mut Reader<'_>,
    start: usize,
    fixed: usize,
    vertical: bool,
    exp_mod: f64,
) -> Option<f64> {
    let max_len = walk_max_len(exp_mod);
    let s = start as isize;
    let (up_c, p) = walk(reader, s, fixed, -1, vertical, true, max_len)?;
    let (r1, p) = walk(reader, p, fixed, -1, vertical, false, max_len)?;
    if !has_dark_wall(reader, p, fixed, vertical) {
        return None;
    }
    let (dn_c, q) = walk(reader, s + 1, fixed, 1, vertical, true, max_len).unwrap_or((0, s + 1));
    let r2 = up_c + dn_c;
    let (r3, end) = walk(reader, q, fixed, 1, vertical, false, max_len)?;
    if !has_dark_wall(reader, end, fixed, vertical) || !runs_agree(r1, r2, r3, exp_mod) {
        return None;
    }
    Some(end as f64 - r3 as f64 - r2 as f64 * 0.5)
}

/// Checks all 25 modules of a 5x5 alignment pattern along the estimated QR grid axes.
/// This stops random data modules inside wide keystone windows from matching as alignments.
fn verify_5x5(reader: &mut Reader<'_>, pt: Point, basis: AlignBasis) -> bool {
    let (width, height) = (reader.width() as f64, reader.height() as f64);
    let mut matches = 0u8;
    for dy in -2i32..=2 {
        for dx in -2i32..=2 {
            let sx = pt.x + f64::from(dx) * basis.ux + f64::from(dy) * basis.vx;
            let sy = pt.y + f64::from(dx) * basis.uy + f64::from(dy) * basis.vy;
            if !sx.is_finite()
                || !sy.is_finite()
                || sx < 0.0
                || sy < 0.0
                || sx >= width
                || sy >= height
            {
                return false;
            }
            let want_dark = dx.abs().max(dy.abs()) != 1;
            if reader.is_dark(sx as usize, sy as usize) == want_dark {
                matches += 1;
            }
        }
    }
    matches >= MIN_TEMPLATE_MATCHES
}

/// Cross-checks a row hit whose light, dark and light runs already fit the module size.
fn check_align_hit(
    reader: &mut Reader<'_>,
    end_r3: usize,
    y: usize,
    runs: [usize; 3],
    basis: AlignBasis,
) -> Option<Point> {
    let cx_est = end_r3 as f64 - runs[2] as f64 - runs[1] as f64 * 0.5;
    if !cx_est.is_finite() || cx_est < 0.0 || cx_est >= reader.width() as f64 {
        return None;
    }
    let cx_int = cx_est as usize;
    let cy = cross_check_align(reader, y, cx_int, true, basis.exp_mod)?;
    if !cy.is_finite() || cy < 0.0 || cy >= reader.height() as f64 {
        return None;
    }
    let cx = cross_check_align(reader, cx_int, cy as usize, false, basis.exp_mod)?;
    let pt = Point::new(cx, cy);
    verify_5x5(reader, pt, basis).then_some(pt)
}

/// Checks one row hit and keeps the point nearest the estimate. It reserves the hit's upper-bound
/// cost first and refunds the reads the check didn't make. Returns false once the budget refuses.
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

/// Scans one window row, reading each pixel once. Returns false once the budget refuses.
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

#[cfg(test)]
mod tests {
    use super::{hit_cost, walk_max_len, TEMPLATE_MODULES};

    #[test]
    fn hit_cost_covers_the_most_reads_a_hit_can_make() {
        // A walk reads at most max_len + 1 pixels. A hit makes eight walks, reads four wall
        // pixels and checks the 25-module template, so the reservation must cover all of them.
        for exp_mod in [0.5f64, 1.0, 1.8, 2.0, 3.3, 10.0, 56.0] {
            let most = 8 * (walk_max_len(exp_mod) + 1) + 4 + TEMPLATE_MODULES;
            assert!(hit_cost(exp_mod) >= most, "module size {exp_mod}");
        }
    }
}
