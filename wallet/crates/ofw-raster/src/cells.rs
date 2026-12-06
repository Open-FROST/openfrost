//! This module keeps a fill's accumulation cells in an `ofw_secret::Secret`, so the drop of the
//! `Secret` wipes the coverage of a shape when the fill ends, on every way out of the fill, a panic
//! included. That drop is the only wipe, so a buffer of up to 256 MiB is wiped once.

use ofw_secret::Secret;

/// Each cell is an `f32`, kept as four bytes in native order.
pub(crate) const CELL: usize = 4;

/// `Cells` holds one `f32` per pixel, each starting at zero. It allocates once, never
/// reallocates, and has no `Clone` and no `Debug`.
pub(crate) struct Cells {
    bytes: Secret,
}

impl Cells {
    /// `zeroed` gives `len` cells. The caller keeps `len` within [`crate::MAX_PIXELS`].
    pub(crate) fn zeroed(len: usize) -> Cells {
        Cells {
            bytes: Secret::zeroed(len * CELL),
        }
    }

    /// `get` gives the cell at `index`.
    pub(crate) fn get(&self, index: usize) -> f32 {
        let mut cell = [0; CELL];
        cell.copy_from_slice(&self.bytes.as_bytes()[index * CELL..][..CELL]);
        f32::from_ne_bytes(cell)
    }

    /// `run` gives `len` cells in order, from the cell at `start`.
    pub(crate) fn run(&self, start: usize, len: usize) -> impl Iterator<Item = f32> + '_ {
        let bytes = &self.bytes.as_bytes()[start * CELL..][..len * CELL];
        bytes
            .chunks_exact(CELL)
            .map(|cell| f32::from_ne_bytes([cell[0], cell[1], cell[2], cell[3]]))
    }

    /// `add` adds `delta` to the cell at `index`.
    pub(crate) fn add(&mut self, index: usize, delta: f32) {
        let sum = self.get(index) + delta;
        let cell = &mut self.bytes.as_mut_bytes()[index * CELL..][..CELL];
        cell.copy_from_slice(&sum.to_ne_bytes());
    }
}

/// In the unit tests, a drop records the cells and arms the drop hook of the `Secret`, whose own
/// drop runs next and wipes the cells.
#[cfg(test)]
impl Drop for Cells {
    fn drop(&mut self) {
        ofw_secret::watch::watch(&mut self.bytes);
    }
}

#[cfg(test)]
mod tests {
    use std::panic::{catch_unwind, AssertUnwindSafe};

    use ofw_secret::watch::{self, Wiped};

    use super::CELL;
    use crate::canvas::{Canvas, Color};
    use crate::coverage::Mask;
    use crate::fill::fill_path;
    use crate::path::Path;
    use crate::test_target::Probe;

    fn triangle() -> Path {
        let mut path = Path::new();
        path.move_to(1.5, 0.5).line_to(7.0, 3.2).line_to(0.5, 6.5);
        path
    }

    /// `assert_wiped` checks that one buffer of `len` bytes held coverage, and that the
    /// `Secret`'s own drop left every byte of the buffer zero.
    fn assert_wiped(record: &[Wiped], len: usize) {
        assert_eq!(record.len(), 1, "one buffer is wiped");
        let before = record[0].before();
        let after = record[0].after();
        assert_eq!((before.len(), after.bytes.len()), (len, len));
        assert!(
            before.iter().any(|&byte| byte != 0),
            "the buffer held coverage"
        );
        assert_eq!(after.len, 0);
        let zero = after.bytes.iter().all(|&byte| byte == 0);
        assert!(zero, "the wipe left a byte");
    }

    #[test]
    fn a_fill_wipes_its_coverage_when_the_fill_ends() {
        watch::take();
        let mut canvas = Canvas::new(8, 8).unwrap();
        fill_path(&mut canvas, &triangle(), Color::hex(0x102F3B));
        assert_wiped(&watch::take(), 7 * 7 * CELL);
        assert_ne!(canvas.pixel(2, 3), 0);
    }

    #[test]
    fn a_fill_that_fails_partway_wipes_its_coverage() {
        watch::take();
        let mut probe = Probe::new(8, 8);
        probe.fail = true;
        let fill = || fill_path(&mut probe, &triangle(), Color::hex(0x102F3B));
        assert!(catch_unwind(AssertUnwindSafe(fill)).is_err());
        assert_wiped(&watch::take(), 7 * 7 * CELL);
    }

    #[test]
    fn a_mask_from_a_path_wipes_its_coverage() {
        watch::take();
        let mask = Mask::from_path(&triangle(), 8, 8).unwrap();
        assert_wiped(&watch::take(), 8 * 8 * CELL);
        assert!(mask.alpha.iter().any(|&alpha| alpha != 0));
    }
}
