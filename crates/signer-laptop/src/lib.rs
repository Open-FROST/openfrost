//! This crate is the OpenFROST laptop signer. It runs `signer-core` in a window and talks to the
//! Frostsnap app over a serial cable.
//!
//! The session runs on a thread of its own ([`engine`]) over the laptop's end of the cable
//! ([`cable`]). It puts its prompts up in [`prompts`], which the window draws ([`screens`]) and
//! answers. [`app`] ties these together, with setup or unlock first and then the running signer.

#![warn(missing_docs)]

pub mod app;
pub mod args;
pub mod cable;
pub mod engine;
pub mod ports;
pub mod prompts;
pub mod screens;
pub mod state;
pub mod text;
pub mod words;
