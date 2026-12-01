//! The OpenFROST laptop signer: `signer-core` talking to the Frostsnap app over a serial cable.
//!
//! The session runs on a thread of its own ([`engine`]) over the laptop's end of the cable
//! ([`cable`]). It puts its prompts up in [`prompts`], for a screen to draw and answer.

pub mod args;
pub mod cable;
pub mod engine;
pub mod ports;
pub mod prompts;
pub mod state;
pub mod text;
pub mod words;
