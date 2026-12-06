//! Work budgets that one `scan::read` call shares across its primary and despeckle passes.
//!
//! The point budget bounds grid sampling and, through it, grid decoding, because both scale with
//! the modules sampled. No separate cap on grid count exists, so damaged codes can't use up a
//! small grid allowance before a clean code gets its turn.

/// Maximum homography point projections during one `scan::read` call across both passes.
pub(crate) const MAX_SAMPLE_POINTS_PER_READ: usize = 1_000_000;
/// Maximum pixel reads by alignment searches during one `scan::read` call across both passes.
pub(crate) const MAX_ALIGN_PIXELS_PER_READ: usize = 2_000_000;

/// Shared per-call budget enforced across both primary and despeckle passes.
pub(crate) struct ReadBudget {
    sample_points: usize,
    align_pixels: usize,
    align_refused: bool,
    exhausted: bool,
    #[cfg(test)]
    full_grids: usize,
    #[cfg(test)]
    align_reads: usize,
}

impl ReadBudget {
    pub(crate) fn new() -> Self {
        Self {
            sample_points: 0,
            align_pixels: 0,
            align_refused: false,
            exhausted: false,
            #[cfg(test)]
            full_grids: 0,
            #[cfg(test)]
            align_reads: 0,
        }
    }

    pub(crate) fn exhausted(&self) -> bool {
        self.exhausted
    }

    pub(crate) fn take_point(&mut self) -> bool {
        if self.sample_points >= MAX_SAMPLE_POINTS_PER_READ {
            self.exhausted = true;
            return false;
        }
        self.sample_points += 1;
        true
    }

    /// Counts one full grid for the tests. The point budget bounds the grid's work.
    pub(crate) fn note_grid(&mut self) {
        #[cfg(test)]
        {
            self.full_grids += 1;
        }
    }

    /// Reserves `pixels` alignment-search reads before they happen. A refusal ends every
    /// later search in this call, so triples fall back to the parallelogram corner. Sampling
    /// continues, because an alignment search only refines a transform.
    pub(crate) fn take_align(&mut self, pixels: usize) -> bool {
        let total = self.align_pixels.saturating_add(pixels);
        if self.align_refused || total > MAX_ALIGN_PIXELS_PER_READ {
            self.align_refused = true;
            return false;
        }
        self.align_pixels = total;
        true
    }

    /// Returns reserved reads that a check didn't make, so the budget pays for real reads only.
    pub(crate) fn refund_align(&mut self, pixels: usize) {
        self.align_pixels = self.align_pixels.saturating_sub(pixels);
    }

    /// Counts the pixels alignment searches really read, apart from the charges.
    #[cfg(test)]
    pub(crate) fn note_align_reads(&mut self, reads: usize) {
        self.align_reads += reads;
    }

    #[cfg(test)]
    pub(crate) fn stats(&self) -> (usize, usize, bool) {
        (self.full_grids, self.sample_points, self.exhausted)
    }

    #[cfg(test)]
    pub(crate) fn align_stats(&self) -> (usize, usize, bool) {
        (self.align_pixels, self.align_reads, self.align_refused)
    }
}

#[cfg(test)]
mod tests {
    use super::{ReadBudget, MAX_ALIGN_PIXELS_PER_READ};

    #[test]
    fn a_refused_alignment_budget_stays_refused() {
        let mut budget = ReadBudget::new();
        assert!(budget.take_align(MAX_ALIGN_PIXELS_PER_READ - 10));
        assert!(!budget.take_align(20));
        // A smaller reservation would fit, and a refund would make room, but the refusal holds.
        assert!(!budget.take_align(5));
        budget.refund_align(1_000);
        assert!(!budget.take_align(5));
    }
}
