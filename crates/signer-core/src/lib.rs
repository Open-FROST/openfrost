//! A FROST signer that speaks the Frostsnap Signer Protocol v1.
//!
//! Every piece of FROST, nonce and key-derivation logic comes from `frostsnap_core`. This crate
//! supplies only what a signer around it needs: the device PRF, encrypted storage, the transport,
//! the protocol session and the user prompts.

pub mod flows;
pub mod identity;
pub mod prf;
pub mod session;
pub mod signer;
pub mod storage;
mod summary;
pub mod transport;
pub mod ui;
