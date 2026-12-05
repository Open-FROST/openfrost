//! This module holds a target for the unit tests that counts the pixels drawing visits, and can
//! fail partway through a drawing call.

use std::cell::Cell;

use crate::clip::{Bounds, Clips};
use crate::target::{Pixels, Target};

/// `Probe` is a transparent target that keeps no pixels. It counts each pixel read or written,
/// and panics on its first write when `fail` is set.
pub(crate) struct Probe {
    clips: Clips,
    visits: Cell<usize>,
    pub(crate) fail: bool,
}

impl Probe {
    pub(crate) fn new(width: u32, height: u32) -> Probe {
        Probe {
            clips: Clips::new(width, height),
            visits: Cell::new(0),
            fail: false,
        }
    }

    pub(crate) fn visits(&self) -> usize {
        self.visits.get()
    }
}

impl Pixels for Probe {
    fn clip(&self) -> Bounds {
        self.clips.current()
    }

    fn get(&self, _x: u32, _y: u32) -> u32 {
        self.visits.set(self.visits.get() + 1);
        0
    }

    fn set(&mut self, _x: u32, _y: u32, _pixel: u32) {
        assert!(!self.fail, "the probe fails on its first write");
        self.visits.set(self.visits.get() + 1);
    }
}

impl Target for Probe {}
