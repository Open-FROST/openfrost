//! What the signer shows, and the screen it shows it on.

pub mod content;
pub mod draw;
pub mod frame;
pub mod page;
pub mod pickers;
pub mod text;

use frame::Frame;
use std::io;

/// The hardware: a screen that shows whole frames.
pub trait Display {
    fn show(&mut self, frame: &Frame) -> io::Result<()>;
}
