//! These modules hold what the signer shows, and the screen where it appears.

pub mod content;
pub mod draw;
pub mod frame;
pub mod page;
pub mod pickers;
pub mod text;

use frame::Frame;
use std::io;

/// `Display` is the hardware screen, which shows whole frames.
pub trait Display {
    /// `show` puts `frame` on the screen.
    fn show(&mut self, frame: &Frame) -> io::Result<()>;
}
