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
    exhausted: bool,
    #[cfg(test)]
    full_grids: usize,
}

impl ReadBudget {
    pub(crate) fn new() -> Self {
        Self {
            sample_points: 0,
            align_pixels: 0,
            exhausted: false,
            #[cfg(test)]
            full_grids: 0,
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

    /// Charges `pixels` alignment-search reads. A refusal fills the alignment budget, so every
    /// later search in this call finds nothing and triples fall back to the parallelogram corner.
    /// Sampling continues, because an alignment search only refines a transform.
    pub(crate) fn take_align(&mut self, pixels: usize) -> bool {
        match self.align_pixels.checked_add(pixels) {
            Some(total) if total <= MAX_ALIGN_PIXELS_PER_READ => {
                self.align_pixels = total;
                true
            }
            _ => {
                self.align_pixels = MAX_ALIGN_PIXELS_PER_READ;
                false
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn stats(&self) -> (usize, usize, bool) {
        (self.full_grids, self.sample_points, self.exhausted)
    }

    #[cfg(test)]
    pub(crate) fn align_pixels(&self) -> usize {
        self.align_pixels
    }
}
