//! Bounded QR finder-pattern search using 1:1:3:1:1 horizontal scans and V/H cross-checks.

#[cfg(test)]
use std::cell::Cell;

use super::binarize::BinaryImage;

#[cfg(test)]
#[path = "finder_tests.rs"]
mod tests;

/// Maximum distinct finder candidates retained per frame.
pub(crate) const MAX_FINDER_CANDIDATES: usize = 32;

const CROSS_CHECK_BUDGET_FACTOR: usize = 2;
const MIN_CROSS_CHECK_BUDGET: usize = 4_096;

#[cfg(test)]
thread_local! {
    static LAST_CROSS_CHECK_PIXELS: Cell<usize> = const { Cell::new(0) };
    static LAST_BUDGET_HIT: Cell<bool> = const { Cell::new(false) };
}

/// One merged finder-pattern centre candidate.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FinderCandidate {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) mod_x: f64,
    pub(crate) mod_y: f64,
    pub(crate) module_size: f64,
    pub(crate) count: usize,
}

#[derive(Clone, Copy)]
struct ScanAxis {
    fixed: usize,
    vertical: bool,
}

impl ScanAxis {
    fn limit(self, img: &BinaryImage) -> isize {
        (if self.vertical { img.height } else { img.width }) as isize
    }

    fn is_dark(self, img: &BinaryImage, pos: usize) -> bool {
        if self.vertical {
            img.is_dark(self.fixed, pos)
        } else {
            img.is_dark(pos, self.fixed)
        }
    }
}

struct Budget {
    used: usize,
    limit: usize,
}

impl Budget {
    fn new(width: usize, height: usize) -> Self {
        let limit = width
            .saturating_mul(height)
            .saturating_mul(CROSS_CHECK_BUDGET_FACTOR)
            .max(MIN_CROSS_CHECK_BUDGET);
        Self { used: 0, limit }
    }

    fn take(&mut self) -> bool {
        if self.used >= self.limit {
            return false;
        }
        self.used += 1;
        true
    }

    fn exhausted(&self) -> bool {
        self.used >= self.limit
    }
}

fn to_index(val: f64, limit: usize) -> Option<usize> {
    if !val.is_finite() || val < 0.0 || limit == 0 {
        return None;
    }
    Some((val as usize).min(limit - 1))
}

fn matches_ratio(runs: &[usize; 5]) -> bool {
    let total: usize = runs.iter().sum();
    if total < 7 {
        return false;
    }
    for &idx in &[0usize, 1, 3, 4] {
        let scaled = runs[idx] * 14;
        if scaled <= total || scaled >= 3 * total {
            return false;
        }
    }
    let mid = runs[2] * 14;
    mid > 4 * total && mid < 8 * total
}

fn centre_from_end(end: usize, runs: &[usize; 5]) -> f64 {
    end as f64 - (runs[4] + runs[3]) as f64 - runs[2] as f64 * 0.5
}

fn walk_run(
    img: &BinaryImage,
    axis: ScanAxis,
    mut pos: isize,
    step: isize,
    want_dark: bool,
    max_len: usize,
    budget: &mut Budget,
) -> Option<(usize, isize)> {
    let limit = axis.limit(img);
    let mut len = 0usize;
    while pos >= 0 && pos < limit && len <= max_len {
        if !budget.take() {
            return None;
        }
        if axis.is_dark(img, pos as usize) != want_dark {
            break;
        }
        len += 1;
        pos += step;
    }
    (len > 0 && len <= max_len).then_some((len, pos))
}

fn cross_check(
    img: &BinaryImage,
    axis: ScanAxis,
    start: usize,
    max_center: usize,
    orig_total: usize,
    budget: &mut Budget,
) -> Option<(f64, usize)> {
    let s = start as isize;
    let (up_mid, p) = walk_run(img, axis, s, -1, true, max_center, budget)?;
    let (r1, p) = walk_run(img, axis, p, -1, false, max_center, budget)?;
    let (r0, _) = walk_run(img, axis, p, -1, true, max_center, budget)?;
    let (dn_mid, q) = walk_run(img, axis, s + 1, 1, true, max_center, budget).unwrap_or((0, s + 1));
    let r2 = up_mid + dn_mid;
    if r2 > max_center * 2 {
        return None;
    }
    let (r3, q) = walk_run(img, axis, q, 1, false, max_center, budget)?;
    let (r4, end) = walk_run(img, axis, q, 1, true, max_center, budget)?;
    let runs = [r0, r1, r2, r3, r4];
    let total: usize = runs.iter().sum();
    if !matches_ratio(&runs) || 5 * total.abs_diff(orig_total) > 2 * orig_total {
        return None;
    }
    Some((centre_from_end(end as usize, &runs), total))
}

fn skip_when_capped(candidates: &[FinderCandidate], cx: f64, cy: f64, est_mod: f64) -> bool {
    if candidates.len() < MAX_FINDER_CANDIDATES {
        return false;
    }
    !candidates.iter().any(|c| {
        let tol = (c.module_size.max(est_mod) * 2.0).max(2.0);
        (cx - c.x).abs() <= tol && (cy - c.y).abs() <= tol
    })
}

fn merge_or_push(candidates: &mut Vec<FinderCandidate>, cx: f64, cy: f64, mod_x: f64, mod_y: f64) {
    let est_mod = 0.5 * (mod_x + mod_y);
    for cand in candidates.iter_mut() {
        let tol = cand.module_size.max(est_mod).max(1.0);
        let mod_ok = (est_mod - cand.module_size).abs() <= tol * 0.5;
        if (cx - cand.x).abs() <= tol && (cy - cand.y).abs() <= tol && mod_ok {
            let n = cand.count as f64;
            cand.x = (cand.x * n + cx) / (n + 1.0);
            cand.y = (cand.y * n + cy) / (n + 1.0);
            cand.mod_x = (cand.mod_x * n + mod_x) / (n + 1.0);
            cand.mod_y = (cand.mod_y * n + mod_y) / (n + 1.0);
            cand.module_size = 0.5 * (cand.mod_x + cand.mod_y);
            cand.count += 1;
            return;
        }
    }
    if candidates.len() < MAX_FINDER_CANDIDATES {
        candidates.push(FinderCandidate {
            x: cx,
            y: cy,
            mod_x,
            mod_y,
            module_size: est_mod,
            count: 1,
        });
    }
}

fn refine_hit(
    img: &BinaryImage,
    cx_est: f64,
    y: usize,
    runs: &[usize; 5],
    budget: &mut Budget,
) -> Option<(f64, f64, f64, f64)> {
    let h_total: usize = runs.iter().sum();
    let cx_int = to_index(cx_est, img.width)?;
    let max_c = runs[2].saturating_mul(2).max(2);
    let v_axis = ScanAxis {
        fixed: cx_int,
        vertical: true,
    };
    let (cy, v_tot) = cross_check(img, v_axis, y, max_c, h_total, budget)?;
    let cy_int = to_index(cy, img.height)?;
    let h_axis = ScanAxis {
        fixed: cy_int,
        vertical: false,
    };
    let (cx, h2_tot) = cross_check(img, h_axis, cx_int, max_c, v_tot, budget)?;
    Some((cx, cy, h2_tot as f64 / 7.0, v_tot as f64 / 7.0))
}

fn check_hit(
    img: &BinaryImage,
    end_x: usize,
    y: usize,
    runs: &[usize; 5],
    candidates: &mut Vec<FinderCandidate>,
    budget: &mut Budget,
) {
    let h_total: usize = runs.iter().sum();
    let cx_est = centre_from_end(end_x, runs);
    if skip_when_capped(candidates, cx_est, y as f64, h_total as f64 / 7.0) {
        return;
    }
    if let Some((cx, cy, mod_x, mod_y)) = refine_hit(img, cx_est, y, runs, budget) {
        merge_or_push(candidates, cx, cy, mod_x, mod_y);
    }
}

fn finish_run(runs: &mut [usize; 5], len: usize, done: &mut usize, was_dark: bool) -> bool {
    runs.rotate_left(1);
    runs[4] = len;
    *done += 1;
    was_dark && *done >= 5 && matches_ratio(runs)
}

fn scan_row(
    img: &BinaryImage,
    y: usize,
    candidates: &mut Vec<FinderCandidate>,
    budget: &mut Budget,
) {
    let Some(row) = img.dark.get(y * img.width..(y + 1) * img.width) else {
        return;
    };
    let (mut runs, mut cur_len, mut done) = ([0usize; 5], 0usize, 0usize);
    let mut cur_dark = row.first().copied().unwrap_or(0) != 0;
    for (x, &px) in row.iter().enumerate() {
        let dark = px != 0;
        if dark == cur_dark {
            cur_len += 1;
            continue;
        }
        if finish_run(&mut runs, cur_len, &mut done, cur_dark) {
            check_hit(img, x, y, &runs, candidates, budget);
            if budget.exhausted() {
                return;
            }
        }
        (cur_dark, cur_len) = (dark, 1);
    }
    if finish_run(&mut runs, cur_len, &mut done, cur_dark) {
        check_hit(img, img.width, y, &runs, candidates, budget);
    }
}

/// Scans `img` for finder patterns within the pixel budget and candidate cap.
pub(crate) fn find_candidates(img: &BinaryImage) -> Vec<FinderCandidate> {
    let mut candidates = Vec::new();
    if img.width < 7 || img.height < 7 {
        return candidates;
    }
    let mut budget = Budget::new(img.width, img.height);
    for y in 0..img.height {
        if budget.exhausted() {
            break;
        }
        scan_row(img, y, &mut candidates, &mut budget);
    }
    #[cfg(test)]
    {
        LAST_CROSS_CHECK_PIXELS.with(|c| c.set(budget.used));
        LAST_BUDGET_HIT.with(|c| c.set(budget.exhausted()));
    }
    candidates
}
