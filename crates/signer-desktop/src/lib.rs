//! This crate is the OpenFROST reference signer on a desktop, for development. Never use it for
//! real funds. A share on the same computer as the Frostsnap app weakens the threshold, because
//! that computer then holds a share and also draws the screen that should check the app's requests.

#![warn(missing_docs)]

pub mod args;
mod lines;
pub mod pty;
pub mod terminal_ui;
