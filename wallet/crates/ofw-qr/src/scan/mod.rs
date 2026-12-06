//! This module reads QR codes from grayscale camera frames.

pub(crate) mod binarize;
pub(crate) mod finder;
pub(crate) mod frame;
pub(crate) mod grid_decode;
pub(crate) mod parse;
pub(crate) mod rs_decode;

pub use frame::{Frame, FrameError, MAX_FRAME_SIDE};

/// Maximum number of distinct QR payloads returned from one frame.
pub const MAX_CODES_PER_FRAME: usize = 4;
