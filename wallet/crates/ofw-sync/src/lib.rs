//! Synchronization adapters for the watch-only wallet.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

#[cfg(test)]
mod tests;

mod backend;
pub use backend::CoreBackend;
