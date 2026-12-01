//! The OpenFROST reference signer on a Raspberry Pi Zero 2 W with Adafruit's 1.3" TFT Bonnet: a
//! 240×240 screen, a 5-way joystick and two buttons. It talks to the Frostsnap app over a USB
//! serial gadget.
//!
//! Everything but the hardware drivers runs and is tested on any Unix host: the hardware sits
//! behind the small [`input::Buttons`] and [`screen::Display`] traits.

pub mod board;
pub mod entry;
pub mod input;
pub mod screen;
pub mod startup;
pub mod ui;
