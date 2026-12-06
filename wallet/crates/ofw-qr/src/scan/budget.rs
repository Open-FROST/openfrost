//! Work budgets that one `scan::read` call shares across its primary and despeckle passes.

/// Maximum full grids sampled during one `scan::read` call across both passes.
pub(crate) const MAX_FULL_GRIDS_PER_READ: usize = 24;
/// Maximum homography point projections during one `scan::read` call across both passes.
pub(crate) const MAX_SAMPLE_POINTS_PER_READ: usize = 1_000_000;
/// Maximum pixel reads by alignment searches during one `scan::read` call across both passes.
pub(crate) const MAX_ALIGN_PIXELS_PER_READ: usize = 2_000_000;

/// Shared per-call budget enforced across both primary and despeckle passes.
pub(crate) struct ReadBudget {
    full_grids: usize,
    sample_points: usize,
    align_pixels: usize,
    exhausted: bool,
}

impl ReadBudget {
    pub(crate) fn new() -> Self {
        Self {
            full_grids: 0,
            sample_points: 0,
            align_pixels: 0,
            exhausted: false,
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

    pub(crate) fn take_grid(&mut self) -> bool {
        if self.full_grids >= MAX_FULL_GRIDS_PER_READ {
            self.exhausted = true;
            return false;
        }
        self.full_grids += 1;
        true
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
