//! This crate is the OpenFROST reference signer on a desktop, for development. Never use it for
//! real funds, because a share on the same computer as the Frostsnap app defeats the threshold.

#![warn(missing_docs)]

pub mod args;
mod lines;
pub mod pty;
pub mod terminal_ui;
