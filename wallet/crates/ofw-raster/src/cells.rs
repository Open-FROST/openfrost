//! This module keeps a fill's accumulation cells in a buffer of fixed size, wiped with
//! `ofw_secret::wipe` when the fill ends, on every way out of the fill, a panic included.
//!
//! The cells don't sit in an `ofw_secret::Secret`, because a `Secret` wipes itself again as it is
//! freed. A fill's buffer can reach 256 MiB, and the drop below wipes every byte once already.

use ofw_secret::wipe;

/// Each cell is an `f32`, kept as four bytes in native order.
pub(crate) const CELL: usize = 4;

/// `Cells` holds one `f32` per pixel, each starting at zero. It allocates once, never
/// reallocates, and has no `Clone` and no `Debug`.
pub(crate) struct Cells {
    bytes: Box<[u8]>,
}

impl Cells {
    /// `zeroed` gives `len` cells. The caller keeps `len` within [`crate::MAX_PIXELS`].
    pub(crate) fn zeroed(len: usize) -> Cells {
        Cells {
            bytes: vec![0; len * CELL].into_boxed_slice(),
        }
    }

    /// `get` gives the cell at `index`.
    pub(crate) fn get(&self, index: usize) -> f32 {
        let mut cell = [0; CELL];
        cell.copy_from_slice(&self.bytes[index * CELL..][..CELL]);
        f32::from_ne_bytes(cell)
    }

    /// `add` adds `delta` to the cell at `index`.
    pub(crate) fn add(&mut self, index: usize, delta: f32) {
        let sum = self.get(index) + delta;
        self.bytes[index * CELL..][..CELL].copy_from_slice(&sum.to_ne_bytes());
    }
}

impl Drop for Cells {
    fn drop(&mut self) {
        #[cfg(test)]
        let before = crate::wiped::snapshot(&self.bytes);
        wipe(&mut self.bytes);
        #[cfg(test)]
        crate::wiped::record(before, &self.bytes);
    }
}

#[cfg(test)]
mod tests {
    use std::panic::{catch_unwind, AssertUnwindSafe};

    use super::CELL;
    use crate::canvas::{Canvas, Color};
    use crate::coverage::Mask;
    use crate::fill::fill_path;
    use crate::path::Path;
    use crate::test_target::Probe;
    use crate::wiped::{self, Wiped};

    fn triangle() -> Path {
        let mut path = Path::new();
        path.move_to(1.5, 0.5).line_to(7.0, 3.2).line_to(0.5, 6.5);
        path
    }

    /// `assert_wiped` checks that one buffer of `len` bytes held coverage and was wiped.
    fn assert_wiped(record: &[Wiped], len: usize) {
        assert_eq!(record.len(), 1, "one buffer is wiped");
        let Wiped { before, after } = &record[0];
        assert_eq!((before.len(), after.len()), (len, len));
        assert!(
            before.iter().any(|&byte| byte != 0),
            "the buffer held coverage"
        );
        assert!(after.iter().all(|&byte| byte == 0), "the wipe left a byte");
    }

    #[test]
    fn a_fill_wipes_its_coverage_when_the_fill_ends() {
        wiped::take();
        let mut canvas = Canvas::new(8, 8).unwrap();
        fill_path(&mut canvas, &triangle(), Color::hex(0x102F3B));
        assert_wiped(&wiped::take(), 7 * 7 * CELL);
        assert_ne!(canvas.pixel(2, 3), 0);
    }

    #[test]
    fn a_fill_that_fails_partway_wipes_its_coverage() {
        wiped::take();
        let mut probe = Probe::new(8, 8);
        probe.fail = true;
        let fill = || fill_path(&mut probe, &triangle(), Color::hex(0x102F3B));
        assert!(catch_unwind(AssertUnwindSafe(fill)).is_err());
        assert_wiped(&wiped::take(), 7 * 7 * CELL);
    }

    #[test]
    fn a_mask_from_a_path_wipes_its_coverage() {
        wiped::take();
        let mask = Mask::from_path(&triangle(), 8, 8).unwrap();
        assert_wiped(&wiped::take(), 8 * 8 * CELL);
        assert!(mask.alpha.iter().any(|&alpha| alpha != 0));
    }
}
