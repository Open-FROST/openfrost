//! This module checks candidate bottom-right alignment hits for QR versions 2 through 40.

use super::binarize::BinaryImage;
use super::perspective::Point;

const MIN_TEMPLATE_MATCHES: u8 = 20;
const TEMPLATE_MODULES: usize = 25;

#[derive(Clone, Copy)]
pub(super) struct AlignBasis {
    pub(super) est: Point,
    pub(super) ux: f64,
    pub(super) uy: f64,
    pub(super) vx: f64,
    pub(super) vy: f64,
    pub(super) exp_mod: f64,
}

/// Reads binary pixels for one alignment search and counts each read, so the budget can charge
/// the reads a candidate check really makes.
pub(super) struct Reader<'a> {
    pub(super) img: &'a BinaryImage,
    pub(super) reads: usize,
}

impl Reader<'_> {
    pub(super) fn is_dark(&mut self, x: usize, y: usize) -> bool {
        self.reads += 1;
        self.img.is_dark(x, y)
    }

    pub(super) fn width(&self) -> usize {
        self.img.width
    }

    pub(super) fn height(&self) -> usize {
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

pub(super) fn runs_agree(r1: usize, r2: usize, r3: usize, exp_mod: f64) -> bool {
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
pub(super) fn hit_cost(exp_mod: f64) -> usize {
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
pub(super) fn check_align_hit(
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
