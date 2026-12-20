//! Unit tests for finder-pattern scanning and the cross-check pixel budget.

use super::*;

fn draw_finder(buf: &mut [u8], w: usize, ox: usize, oy: usize, scale: usize) {
    for r in 0..7usize {
        for c in 0..7usize {
            if r.abs_diff(3).max(c.abs_diff(3)) == 2 {
                continue;
            }
            for dy in 0..scale {
                let row = (oy + r * scale + dy) * w + ox + c * scale;
                buf[row..row + scale].fill(1);
            }
        }
    }
}

#[test]
fn finds_three_finders_at_scale_1_and_scale_4() {
    for scale in [1usize, 4] {
        let side = 29 * scale;
        let mut dark = vec![0u8; side * side];
        draw_finder(&mut dark, side, 4 * scale, 4 * scale, scale);
        draw_finder(&mut dark, side, 18 * scale, 4 * scale, scale);
        draw_finder(&mut dark, side, 4 * scale, 18 * scale, scale);
        let bin = BinaryImage {
            width: side,
            height: side,
            dark: dark.into(),
        };
        let found = find_candidates(&bin);
        assert_eq!(found.len(), 3, "scale {scale}");
        for cand in &found {
            assert!(cand.count >= 2);
            assert!((cand.module_size - scale as f64).abs() < 0.5);
        }
    }
}

#[test]
fn cross_check_budget_caps_hostile_striped_frame() {
    // Overlapping 1:1:3:1:1 horizontal runs (period 6) with 5-dark / 1-light vertical stripes
    // force long vertical cross-checks that never produce a valid finder, proving the pixel budget
    // stops work independently of the candidate cap.
    let (w, h) = (240usize, 240usize);
    let pat = [1u8, 0, 1, 1, 1, 0];
    let mut dark = vec![0u8; w * h];
    for y in 0..h {
        if y % 6 == 5 {
            continue;
        }
        for x in 0..w {
            dark[y * w + x] = pat[x % pat.len()];
        }
    }
    let bin = BinaryImage {
        width: w,
        height: h,
        dark: dark.into(),
    };
    let found = find_candidates(&bin);
    assert!(found.len() <= MAX_FINDER_CANDIDATES);
    assert!(LAST_BUDGET_HIT.with(Cell::get));
    assert_eq!(
        LAST_CROSS_CHECK_PIXELS.with(Cell::get),
        w * h * CROSS_CHECK_BUDGET_FACTOR
    );
}

#[test]
fn decoy_flood_stays_within_budget_and_keeps_stronger_bottom_finder() {
    let (w, h) = (960usize, 560usize);
    let mut dark = vec![0u8; w * h];
    for y in (4..420).step_by(24) {
        for x in (4..w - 20).step_by(24) {
            draw_finder(&mut dark, w, x, y, 2);
        }
    }
    // Place one scale-4 finder below >600 scale-2 decoys.
    draw_finder(&mut dark, w, 460, 480, 4);
    let bin = BinaryImage {
        width: w,
        height: h,
        dark: dark.into(),
    };
    let found = find_candidates(&bin);
    assert!(found.len() <= MAX_FINDER_CANDIDATES);
    assert!(LAST_CROSS_CHECK_PIXELS.with(Cell::get) <= w * h * CROSS_CHECK_BUDGET_FACTOR);
    assert!(found
        .iter()
        .any(|c| (c.x - 474.0).abs() < 3.0 && (c.y - 494.0).abs() < 3.0 && c.count >= 10));
}

#[test]
fn diagonal_ratio_allows_small_scale_quantization_and_rejects_skew() {
    for quantized in [
        [1, 1, 3, 1, 1],
        [2, 1, 3, 1, 1],
        [1, 2, 3, 1, 1],
        [1, 1, 3, 2, 1],
        [1, 1, 3, 1, 2],
        [2, 2, 6, 2, 2],
    ] {
        assert!(matches_diagonal_ratio(&quantized), "{quantized:?}");
    }
    for skewed in [[3, 1, 3, 1, 1], [1, 1, 8, 1, 1], [1, 1, 1, 1, 1]] {
        assert!(!matches_diagonal_ratio(&skewed), "{skewed:?}");
    }
}

#[test]
fn evictions_draw_on_the_cross_check_budget() {
    // 150 scale-1 finders in each band of rows overflow the 128-entry active band, so most new
    // hits evict. Each eviction visits the full band twice, once for stale entries and once for
    // the weakest one, and those visits draw on the pass budget.
    let (w, h) = (1_200usize, 200usize);
    let mut dark = vec![0u8; w * h];
    for y in (0..h - 7).step_by(8) {
        for x in (0..w - 7).step_by(8) {
            draw_finder(&mut dark, w, x, y, 1);
        }
    }
    let bin = BinaryImage {
        width: w,
        height: h,
        dark: dark.into(),
    };
    find_candidates(&bin);
    let evictions = LAST_EVICTIONS.with(Cell::get);
    assert!(evictions > 0);
    // The last eviction may find less budget left than its cost.
    let limit = w * h * CROSS_CHECK_BUDGET_FACTOR;
    assert!(
        (evictions - 1) * 2 * MAX_ACTIVE_CANDIDATES < limit,
        "{evictions} evictions"
    );
}

#[test]
fn retiring_finders_draw_on_the_cross_check_budget() {
    // 60 scale-1 finders in each 8-row band, each one row lower than the last, retire without
    // filling the 128-entry active band. Once 256 candidates fill the store, each retirement
    // scans the store. That work draws on the pass budget, so the flood ends the search early.
    let (w, h) = (1_200usize, 400usize);
    let mut dark = vec![0u8; w * h];
    for y in (0..h - 16).step_by(8) {
        for k in 0..60usize {
            draw_finder(&mut dark, w, k * 20 + 1, y + k % 8, 1);
        }
    }
    let bin = BinaryImage {
        width: w,
        height: h,
        dark: dark.into(),
    };
    find_candidates(&bin);
    assert_eq!(LAST_EVICTIONS.with(Cell::get), 0);
    assert!(LAST_BUDGET_HIT.with(Cell::get));
}

#[test]
fn store_counts_each_entry_it_visits() {
    // 64 pixels give two buckets plus the bucket for large modules, so every lookup walks every
    // active entry. Hits 2 pixels apart never merge at module size 1.
    let mut store = FinderStore::new(64);
    let hit = |i: usize| Hit {
        x: (2 * (i % 30) + 1) as f64,
        y: (4 * (i / 30) + 1) as f64,
        mod_x: 1.0,
        mod_y: 1.0,
        diag_ok: true,
    };
    for i in 0..MAX_ACTIVE_CANDIDATES {
        store.push(&hit(i), 0);
    }
    // The i-th lookup walks the i entries before it.
    let lookups = MAX_ACTIVE_CANDIDATES * (MAX_ACTIVE_CANDIDATES - 1) / 2;
    assert_eq!(store.take_work(), lookups);

    // A full band: the lookup (128), the stale scan (128), the weakest-entry scan (128) and the
    // rebuild of 3 bucket heads and 127 entries. A count-1 candidate leaves without a store scan.
    store.push(&hit(MAX_ACTIVE_CANDIDATES), 0);
    assert_eq!(store.take_work(), 3 * MAX_ACTIVE_CANDIDATES + 3 + 127);
    assert_eq!(store.evictions, 1);

    // Retiring every entry: the stale scan, the partition and the rebuild of 3 empty heads.
    store.retire_stale(100);
    assert_eq!(store.take_work(), 2 * MAX_ACTIVE_CANDIDATES + 3);
}
