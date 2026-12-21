//! The CBOR subset of CTAP 2.1: a strict decoder for responses and a canonical encoder for
//! requests.

mod decode;
mod encode;
#[cfg(test)]
mod tests;
mod value;

pub use decode::CborError;
pub(crate) use decode::{decode, decode_prefix};
pub(crate) use encode::Encoder;
pub(crate) use value::{Map, Value};
