use bitcoin::Psbt;
use ofw_codec::base64;
use ofw_qr::ur::{UrEncodeError, UrEncoder, UrType};

use crate::{wire, Error, Result};

/// The same binary packet for the file, clipboard and animated QR transports.
pub struct Export(Vec<u8>);

impl Export {
    /// Serialize a standard v0 PSBT and check its encoding.
    pub fn new(psbt: &Psbt) -> Result<Self> {
        if psbt.inputs.len() != psbt.unsigned_tx.input.len()
            || psbt.outputs.len() != psbt.unsigned_tx.output.len()
            || psbt.version != 0
        {
            return Err(Error::Encoding);
        }
        // Never export a map that changes meaning when decoded.
        let bytes = psbt.serialize();
        if wire::decode(&bytes)? != *psbt {
            return Err(Error::Encoding);
        }
        Ok(Self(bytes))
    }

    /// Binary PSBT file bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    /// Canonical padded clipboard text.
    pub fn base64(&self) -> String {
        base64::encode(&self.0)
    }

    /// Start an animated `ur:psbt` stream under the QR codec's own limits.
    pub fn qr(&self, fragment_bytes: usize) -> std::result::Result<UrEncoder, UrEncodeError> {
        UrEncoder::new(UrType::Psbt, &self.0, fragment_bytes)
    }
}
