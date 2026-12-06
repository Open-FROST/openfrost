//! Bounded finder-candidate store with x-bucketed active merging and weakest-entry replacement.

use std::cmp::Ordering;

/// One merged finder-pattern centre candidate.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FinderCandidate {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) mod_x: f64,
    pub(crate) mod_y: f64,
    pub(crate) module_size: f64,
    pub(crate) count: usize,
    /// True once any merged hit passed both diagonal checks.
    pub(crate) diag_ok: bool,
}

/// One cross-checked finder hit, before the store merges it into a candidate.
pub(crate) struct Hit {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) mod_x: f64,
    pub(crate) mod_y: f64,
    pub(crate) diag_ok: bool,
}

/// Maximum distinct finder candidates retained per scan pass.
pub(crate) const MAX_FINDER_CANDIDATES: usize = 256;

pub(crate) const MAX_ACTIVE_CANDIDATES: usize = 128;
const BUCKET_WIDTH: usize = 32;
const MIN_RETAINED_COUNT: usize = 2;
const EMPTY_SLOT: u16 = u16::MAX;

/// Compares two finder candidates from strongest to weakest.
///
/// A candidate that passed the diagonal checks ranks above one that passed only the horizontal
/// and vertical checks. Then more hits and a larger module size rank higher. Ties break by
/// Chebyshev distance `max(x, y)` so all three corners of an upright or rotated symbol stay
/// grouped. Top corners then cannot crowd out bottom-left corners.
pub(crate) fn compare_candidates(a: &FinderCandidate, b: &FinderCandidate) -> Ordering {
    b.diag_ok
        .cmp(&a.diag_ok)
        .then_with(|| b.count.cmp(&a.count))
        .then_with(|| b.module_size.total_cmp(&a.module_size))
        .then_with(|| a.x.max(a.y).total_cmp(&b.x.max(b.y)))
        .then_with(|| a.y.total_cmp(&b.y))
        .then_with(|| a.x.total_cmp(&b.x))
}

fn candidates_match(cand: &FinderCandidate, cx: f64, cy: f64, est_mod: f64) -> bool {
    let tol = cand.module_size.max(est_mod).max(1.0);
    let mod_ok = (est_mod - cand.module_size).abs() <= tol * 0.5;
    (cx - cand.x).abs() <= tol && (cy - cand.y).abs() <= tol && mod_ok
}

fn merge_into(cand: &mut FinderCandidate, hit: &Hit) {
    let n = cand.count as f64;
    cand.x = (cand.x * n + hit.x) / (n + 1.0);
    cand.y = (cand.y * n + hit.y) / (n + 1.0);
    cand.mod_x = (cand.mod_x * n + hit.mod_x) / (n + 1.0);
    cand.mod_y = (cand.mod_y * n + hit.mod_y) / (n + 1.0);
    cand.module_size = 0.5 * (cand.mod_x + cand.mod_y);
    cand.count += 1;
    cand.diag_ok |= hit.diag_ok;
}

fn is_stale(cand: &FinderCandidate, current_y: usize) -> bool {
    current_y as f64 > cand.y + cand.mod_y * 3.0 + 4.0
}

/// Accumulates finder hits row by row in an x-bucketed active band. Finished finders retire into
/// a bounded store that evicts the weakest candidate when full.
///
/// The store counts every entry it visits: bucket links it follows, scans of the active band and
/// the retained store, and bucket rebuilds. The finder search charges that count to its pixel
/// budget, so a flood of look-alikes pays for store work as well as for pixels.
pub(crate) struct FinderStore {
    bucket_count: usize,
    heads: Vec<u16>,
    active: Vec<FinderCandidate>,
    next: Vec<u16>,
    retained: Vec<FinderCandidate>,
    work: usize,
    #[cfg(test)]
    pub(crate) evictions: usize,
}

impl FinderStore {
    pub(crate) fn new(width: usize) -> Self {
        let bucket_count = width.div_ceil(BUCKET_WIDTH).max(1);
        Self {
            bucket_count,
            heads: vec![EMPTY_SLOT; bucket_count + 1],
            active: Vec::new(),
            next: Vec::new(),
            retained: Vec::new(),
            work: 0,
            #[cfg(test)]
            evictions: 0,
        }
    }

    /// Returns the entries visited since the last call and resets the count.
    pub(crate) fn take_work(&mut self) -> usize {
        std::mem::take(&mut self.work)
    }

    /// Merges `hit` into a matching active candidate or inserts it. A full active band first
    /// retires stale candidates, then evicts the weakest one if it's still full.
    pub(crate) fn push(&mut self, hit: &Hit, current_y: usize) {
        let est_mod = 0.5 * (hit.mod_x + hit.mod_y);
        if !hit.x.is_finite() || !hit.y.is_finite() || !est_mod.is_finite() || est_mod <= 0.0 {
            return;
        }
        if let Some(idx) = self.find_match(hit.x, hit.y, est_mod) {
            if let Some(cand) = self.active.get_mut(idx) {
                merge_into(cand, hit);
            }
            return;
        }
        if self.active.len() >= MAX_ACTIVE_CANDIDATES {
            self.retire_stale(current_y);
        }
        if self.active.len() >= MAX_ACTIVE_CANDIDATES {
            self.evict_weakest_active();
        }
        self.insert_active(FinderCandidate {
            x: hit.x,
            y: hit.y,
            mod_x: hit.mod_x,
            mod_y: hit.mod_y,
            module_size: est_mod,
            count: 1,
            diag_ok: hit.diag_ok,
        });
    }

    pub(crate) fn retire_stale(&mut self, current_y: usize) {
        self.work = self.work.saturating_add(self.active.len());
        if !self.active.iter().any(|c| is_stale(c, current_y)) {
            return;
        }
        self.work = self.work.saturating_add(self.active.len());
        let old = std::mem::take(&mut self.active);
        for cand in old {
            if is_stale(&cand, current_y) {
                self.retain(cand);
            } else {
                self.active.push(cand);
            }
        }
        self.rebuild_buckets();
    }

    pub(crate) fn finish(mut self) -> Vec<FinderCandidate> {
        let remaining = std::mem::take(&mut self.active);
        for cand in remaining {
            self.retain(cand);
        }
        self.retained
    }

    fn bucket_for(&self, x: f64, module_size: f64) -> usize {
        if module_size > BUCKET_WIDTH as f64 {
            return self.bucket_count;
        }
        let col = if x <= 0.0 {
            0
        } else {
            (x as usize) / BUCKET_WIDTH
        };
        col.min(self.bucket_count - 1)
    }

    fn find_in_bucket(&mut self, bucket: usize, cx: f64, cy: f64, est_mod: f64) -> Option<usize> {
        let mut slot = self.heads.get(bucket).copied().unwrap_or(EMPTY_SLOT);
        let mut steps = 0usize;
        while slot != EMPTY_SLOT && steps < self.active.len() {
            self.work = self.work.saturating_add(1);
            let idx = usize::from(slot);
            if let Some(cand) = self.active.get(idx) {
                if candidates_match(cand, cx, cy, est_mod) {
                    return Some(idx);
                }
            }
            slot = self.next.get(idx).copied().unwrap_or(EMPTY_SLOT);
            steps += 1;
        }
        None
    }

    fn find_match(&mut self, cx: f64, cy: f64, est_mod: f64) -> Option<usize> {
        let col = if cx <= 0.0 {
            0
        } else {
            (cx as usize) / BUCKET_WIDTH
        }
        .min(self.bucket_count - 1);
        let radius = if est_mod > BUCKET_WIDTH as f64 {
            ((est_mod / BUCKET_WIDTH as f64).ceil() as usize).min(self.bucket_count)
        } else {
            1
        };
        let lo = col.saturating_sub(radius);
        let hi = col.saturating_add(radius).min(self.bucket_count - 1);
        for bucket in lo..=hi {
            if let Some(idx) = self.find_in_bucket(bucket, cx, cy, est_mod) {
                return Some(idx);
            }
        }
        self.find_in_bucket(self.bucket_count, cx, cy, est_mod)
    }

    fn insert_active(&mut self, cand: FinderCandidate) {
        let idx = self.active.len();
        let bucket = self.bucket_for(cand.x, cand.module_size);
        let prev = self.heads.get(bucket).copied().unwrap_or(EMPTY_SLOT);
        self.active.push(cand);
        self.next.push(prev);
        if let Some(head) = self.heads.get_mut(bucket) {
            *head = idx as u16;
        }
    }

    fn rebuild_buckets(&mut self) {
        let visits = self.heads.len().saturating_add(self.active.len());
        self.work = self.work.saturating_add(visits);
        self.heads.fill(EMPTY_SLOT);
        self.next.clear();
        self.next.resize(self.active.len(), EMPTY_SLOT);
        for idx in 0..self.active.len() {
            let Some(cand) = self.active.get(idx) else {
                continue;
            };
            let bucket = self.bucket_for(cand.x, cand.module_size);
            if let (Some(head), Some(next_slot)) =
                (self.heads.get_mut(bucket), self.next.get_mut(idx))
            {
                *next_slot = *head;
                *head = idx as u16;
            }
        }
    }

    fn evict_weakest_active(&mut self) {
        self.work = self.work.saturating_add(self.active.len());
        #[cfg(test)]
        {
            self.evictions += 1;
        }
        let Some((worst_idx, _)) = self
            .active
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| compare_candidates(a, b))
        else {
            return;
        };
        let evicted = self.active.swap_remove(worst_idx);
        self.retain(evicted);
        self.rebuild_buckets();
    }

    fn retain(&mut self, cand: FinderCandidate) {
        if cand.count < MIN_RETAINED_COUNT {
            return;
        }
        if self.retained.len() < MAX_FINDER_CANDIDATES {
            self.retained.push(cand);
            return;
        }
        self.work = self.work.saturating_add(self.retained.len());
        let Some((worst_idx, worst)) = self
            .retained
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| compare_candidates(a, b))
        else {
            return;
        };
        if compare_candidates(&cand, worst) == Ordering::Less {
            if let Some(slot) = self.retained.get_mut(worst_idx) {
                *slot = cand;
            }
        }
    }
}
