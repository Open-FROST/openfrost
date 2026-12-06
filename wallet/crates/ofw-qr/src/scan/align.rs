//! Bounded local search for the bottom-right alignment pattern of QR versions 2 through 40.

use super::binarize::BinaryImage;
use super::perspective::Point;
use super::triples::FinderTriple;

const MAX_ALIGN_RADIUS: usize = 128;
const SEARCH_RADII_MULT: [f64; 3] = [3.0, 6.0, 10.0];

fn run_fits_mod(run: usize, exp_mod: f64) -> bool {
    let r = run as f64;
    r >= (exp_mod * 0.35).max(0.5) && r <= (exp_mod * 1.9).max(2.0)
}

fn runs_agree(r1: usize, r2: usize, r3: usize, exp_mod: f64) -> bool {
    if !run_fits_mod(r1, exp_mod) || !run_fits_mod(r2, exp_mod) || !run_fits_mod(r3, exp_mod) {
        return false;
    }
    let min_r = r1.min(r2).min(r3);
    let max_r = r1.max(r2).max(r3);
    max_r <= min_r * 2 + 1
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
    let max_len = ((exp_mod * 2.2).ceil() as usize).max(3);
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

fn check_align_hit(
    img: &BinaryImage,
    end_r3: usize,
    y: usize,
    r1: usize,
    r2: usize,
    r3: usize,
    exp_mod: f64,
) -> Option<Point> {
    if !runs_agree(r1, r2, r3, exp_mod) {
        return None;
    }
    let cx_est = end_r3 as f64 - r3 as f64 - r2 as f64 * 0.5;
    if !cx_est.is_finite() || cx_est < 0.0 || cx_est >= img.width as f64 {
        return None;
    }
    let cx_int = cx_est as usize;
    let cy = cross_check_align(img, y, cx_int, true, exp_mod)?;
    if !cy.is_finite() || cy < 0.0 || cy >= img.height as f64 {
        return None;
    }
    let cx = cross_check_align(img, cx_int, cy as usize, false, exp_mod)?;
    Some(Point::new(cx, cy))
}

fn update_best(best: &mut Option<(f64, Point)>, pt: Point, est: Point) {
    let dist = pt.dist_sq(est);
    if best.is_none_or(|(bd, _)| dist < bd) {
        *best = Some((dist, pt));
    }
}

fn scan_window_row(
    img: &BinaryImage,
    y: usize,
    x_span: (usize, usize),
    exp_mod: f64,
    est: Point,
    best: &mut Option<(f64, Point)>,
) {
    let (mut r0, mut r1, mut r2, mut r3) = (0usize, 0usize, 0usize, 0usize);
    let (mut cur_dark, mut cur_len) = (img.is_dark(x_span.0, y), 0usize);
    for x in x_span.0..x_span.1 {
        let dark = img.is_dark(x, y);
        if dark == cur_dark {
            cur_len += 1;
            continue;
        }
        if !cur_dark && r0 > 0 && r1 > 0 && r2 > 0 {
            if let Some(pt) = check_align_hit(img, x, y, r1, r2, cur_len, exp_mod) {
                update_best(best, pt, est);
            }
        }
        (r0, r1, r2, r3) = (r1, r2, r3, cur_len);
        (cur_dark, cur_len) = (dark, 1);
    }
}

fn search_window(img: &BinaryImage, est: Point, radius: usize, exp_mod: f64) -> Option<Point> {
    if !est.is_finite() || est.x < 0.0 || est.y < 0.0 {
        return None;
    }
    let cx = (est.x as usize).min(img.width.saturating_sub(1));
    let cy = (est.y as usize).min(img.height.saturating_sub(1));
    let x0 = cx.saturating_sub(radius);
    let x1 = (cx + radius + 1).min(img.width);
    let y0 = cy.saturating_sub(radius);
    let y1 = (cy + radius + 1).min(img.height);
    if x1 <= x0 + 4 || y1 <= y0 + 4 {
        return None;
    }
    let mut best: Option<(f64, Point)> = None;
    for y in y0..y1 {
        scan_window_row(img, y, (x0, x1), exp_mod, est, &mut best);
    }
    best.map(|(_, pt)| pt)
}

/// Searches bounded windows around the predicted bottom-right alignment pattern for `dim >= 25`.
pub(crate) fn find_alignment(
    img: &BinaryImage,
    triple: &FinderTriple,
    dim: usize,
) -> Option<Point> {
    if dim < 25 {
        return None;
    }
    let frac = (dim as f64 - 10.0) / (dim as f64 - 7.0);
    let est = Point::new(
        triple.tl.x + frac * ((triple.tr.x - triple.tl.x) + (triple.bl.x - triple.tl.x)),
        triple.tl.y + frac * ((triple.tr.y - triple.tl.y) + (triple.bl.y - triple.tl.y)),
    );
    if !est.is_finite() {
        return None;
    }
    for mult in SEARCH_RADII_MULT {
        let radius = ((triple.raw_mod * mult).ceil() as usize).clamp(4, MAX_ALIGN_RADIUS);
        if let Some(found) = search_window(img, est, radius, triple.raw_mod) {
            return Some(found);
        }
    }
    None
}
