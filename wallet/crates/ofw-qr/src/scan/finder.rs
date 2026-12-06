//! Bounded QR finder-pattern search using 1:1:3:1:1 horizontal scans and four-axis cross-checks.

#[cfg(test)]
use std::cell::Cell;

use super::binarize::BinaryImage;
use super::finder_store::{FinderCandidate, FinderStore, Hit};

#[cfg(test)]
pub(crate) use super::finder_store::{MAX_ACTIVE_CANDIDATES, MAX_FINDER_CANDIDATES};

#[cfg(test)]
#[path = "finder_tests.rs"]
mod tests;

const CROSS_CHECK_BUDGET_FACTOR: usize = 2;
const MIN_CROSS_CHECK_BUDGET: usize = 4_096;
const RETIRE_INTERVAL: usize = 8;
// At small module sizes, a sqrt(2)-pixel diagonal step can skip across a 1-module ring on a
// rotated finder. Below two pixels a module, a failed diagonal check only lowers a hit's rank, so
// small rotated finders still read while shapes that pass every check outrank look-alikes.
const MIN_DIAG_HV_SPAN: usize = 14;

#[cfg(test)]
thread_local! {
    static LAST_CROSS_CHECK_PIXELS: Cell<usize> = const { Cell::new(0) };
    static LAST_BUDGET_HIT: Cell<bool> = const { Cell::new(false) };
    static LAST_EVICTIONS: Cell<usize> = const { Cell::new(0) };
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

    /// Charges the entries the store visited since the last charge, one unit each, stopping at
    /// the limit.
    fn charge_store(&mut self, store: &mut FinderStore) {
        self.used = self.used.saturating_add(store.take_work()).min(self.limit);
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

fn matches_diagonal_ratio(runs: &[usize; 5]) -> bool {
    let total: usize = runs.iter().sum();
    if total < 6 {
        return false;
    }
    // Allow 0.75-module variance (ZXing) with a 1-pixel quantization floor for small scales.
    let unit_tol = (3 * total).max(28);
    for &idx in &[0usize, 1, 3, 4] {
        if 4 * (7 * runs[idx]).abs_diff(total) > unit_tol {
            return false;
        }
    }
    let mid_tol = (6 * total).max(42);
    4 * (7 * runs[2]).abs_diff(3 * total) <= mid_tol
}

fn centre_from_end(end: usize, runs: &[usize; 5]) -> f64 {
    end as f64 - (runs[4] + runs[3]) as f64 - runs[2] as f64 * 0.5
}

#[allow(clippy::too_many_arguments)]
fn walk_ray(
    img: &BinaryImage,
    mut x: isize,
    mut y: isize,
    dx: isize,
    dy: isize,
    want_dark: bool,
    max_len: usize,
    budget: &mut Budget,
) -> Option<(usize, isize, isize)> {
    let (w, h) = (img.width as isize, img.height as isize);
    let mut len = 0usize;
    while x >= 0 && x < w && y >= 0 && y < h && len <= max_len {
        if !budget.take() {
            return None;
        }
        if img.is_dark(x as usize, y as usize) != want_dark {
            break;
        }
        len += 1;
        x += dx;
        y += dy;
    }
    (len > 0 && len <= max_len).then_some((len, x, y))
}

fn measure_runs(
    img: &BinaryImage,
    x: usize,
    y: usize,
    dx: isize,
    dy: isize,
    max_center: usize,
    budget: &mut Budget,
) -> Option<([usize; 5], isize, isize)> {
    let (sx, sy) = (x as isize, y as isize);
    let (up_mid, px, py) = walk_ray(img, sx, sy, -dx, -dy, true, max_center, budget)?;
    let (r1, px, py) = walk_ray(img, px, py, -dx, -dy, false, max_center, budget)?;
    let (r0, _, _) = walk_ray(img, px, py, -dx, -dy, true, max_center, budget)?;
    let (dn_mid, qx, qy) = walk_ray(img, sx + dx, sy + dy, dx, dy, true, max_center, budget)
        .unwrap_or((0, sx + dx, sy + dy));
    let r2 = up_mid + dn_mid;
    if r2 > max_center * 2 {
        return None;
    }
    let (r3, qx, qy) = walk_ray(img, qx, qy, dx, dy, false, max_center, budget)?;
    let (r4, ex, ey) = walk_ray(img, qx, qy, dx, dy, true, max_center, budget)?;
    Some(([r0, r1, r2, r3, r4], ex, ey))
}

#[allow(clippy::too_many_arguments)]
fn cross_check_axis(
    img: &BinaryImage,
    x: usize,
    y: usize,
    dx: isize,
    dy: isize,
    max_center: usize,
    orig_total: usize,
    budget: &mut Budget,
) -> Option<(f64, usize)> {
    let (runs, ex, ey) = measure_runs(img, x, y, dx, dy, max_center, budget)?;
    let total: usize = runs.iter().sum();
    if !matches_ratio(&runs) || 5 * total.abs_diff(orig_total) > 2 * orig_total {
        return None;
    }
    let end = if dy != 0 { ey } else { ex } as usize;
    Some((centre_from_end(end, &runs), total))
}

fn cross_check_diag(
    img: &BinaryImage,
    cx: usize,
    cy: usize,
    dx: isize,
    dy: isize,
    hv_total: usize,
    budget: &mut Budget,
) -> bool {
    let max_c = (hv_total / 2).max(3);
    let Some((runs, _, _)) = measure_runs(img, cx, cy, dx, dy, max_c, budget) else {
        return false;
    };
    let total: usize = runs.iter().sum();
    // Diagonal step count sits between 0.5x (45-degree turn) and 1.0x (upright) of H/V span.
    matches_diagonal_ratio(&runs) && total * 5 >= hv_total * 2 && total * 2 <= hv_total * 3
}

fn refine_hit(
    img: &BinaryImage,
    cx_est: f64,
    y: usize,
    runs: &[usize; 5],
    budget: &mut Budget,
) -> Option<Hit> {
    let h_total: usize = runs.iter().sum();
    let cx_int = to_index(cx_est, img.width)?;
    let max_c = runs[2].saturating_mul(2).max(2);
    let (cy, v_tot) = cross_check_axis(img, cx_int, y, 0, 1, max_c, h_total, budget)?;
    let cy_int = to_index(cy, img.height)?;
    let (cx, h2_tot) = cross_check_axis(img, cx_int, cy_int, 1, 0, max_c, v_tot, budget)?;
    let cx2_int = to_index(cx, img.width)?;
    let hv_avg = (h2_tot + v_tot) / 2;
    let diag_ok = cross_check_diag(img, cx2_int, cy_int, 1, 1, hv_avg, budget)
        && cross_check_diag(img, cx2_int, cy_int, 1, -1, hv_avg, budget);
    if !diag_ok && hv_avg >= MIN_DIAG_HV_SPAN {
        return None;
    }
    Some(Hit {
        x: cx,
        y: cy,
        mod_x: h2_tot as f64 / 7.0,
        mod_y: v_tot as f64 / 7.0,
        diag_ok,
    })
}

fn check_hit(
    img: &BinaryImage,
    end_x: usize,
    y: usize,
    runs: &[usize; 5],
    store: &mut FinderStore,
    budget: &mut Budget,
) {
    let cx_est = centre_from_end(end_x, runs);
    if let Some(hit) = refine_hit(img, cx_est, y, runs, budget) {
        store.push(&hit, y);
        budget.charge_store(store);
    }
}

fn finish_run(runs: &mut [usize; 5], len: usize, done: &mut usize, was_dark: bool) -> bool {
    runs.rotate_left(1);
    runs[4] = len;
    *done += 1;
    was_dark && *done >= 5 && matches_ratio(runs)
}

fn scan_row(img: &BinaryImage, y: usize, store: &mut FinderStore, budget: &mut Budget) {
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
            check_hit(img, x, y, &runs, store, budget);
            if budget.exhausted() {
                return;
            }
        }
        (cur_dark, cur_len) = (dark, 1);
    }
    if finish_run(&mut runs, cur_len, &mut done, cur_dark) {
        check_hit(img, img.width, y, &runs, store, budget);
    }
}

/// Scans `img` for finder patterns within the pixel budget and candidate cap.
pub(crate) fn find_candidates(img: &BinaryImage) -> Vec<FinderCandidate> {
    if img.width < 7 || img.height < 7 {
        return Vec::new();
    }
    let mut store = FinderStore::new(img.width);
    let mut budget = Budget::new(img.width, img.height);
    for y in 0..img.height {
        if budget.exhausted() {
            break;
        }
        scan_row(img, y, &mut store, &mut budget);
        if y % RETIRE_INTERVAL == RETIRE_INTERVAL - 1 {
            store.retire_stale(y);
            budget.charge_store(&mut store);
        }
    }
    #[cfg(test)]
    {
        LAST_CROSS_CHECK_PIXELS.with(|c| c.set(budget.used));
        LAST_BUDGET_HIT.with(|c| c.set(budget.exhausted()));
        LAST_EVICTIONS.with(|c| c.set(store.evictions));
    }
    store.finish()
}
