use bitcoin::Psbt;
use ofw_codec::base64;
use ofw_qr::ur::{UrEncodeError, UrEncoder, UrType};

use crate::{wire, Error, Result};

/// The same binary packet for the file, clipboard and animated QR transports.
pub struct Export(Vec<u8>);

impl Export {
    /// Serialize a wallet-built or reviewed v0 PSBT, including a signed or
    /// finalized one. Omit all global extended keys on every transport.
    /// Review an outside packet with [`crate::Outside`] first, and use
    /// [`crate::Import`] for later reviews of the same packet.
    pub fn new(psbt: &Psbt) -> Result<Self> {
        let size = preflight(psbt)?;
        crate::output_total(&psbt.unsigned_tx)?;
        if let Some(first) = psbt.xpub.keys().next() {
            if psbt.xpub.keys().any(|key| key.network != first.network) {
                return Err(Error::Network);
            }
            wire::check_xpub_depth(psbt)?;
            // Bound the copy first. Keep the original packet intact for review.
            let mut stripped = psbt.clone();
            stripped.xpub.clear();
            return Self::encode(&stripped, size::measure(&stripped)?);
        }
        Self::encode(psbt, size)
    }

    fn encode(psbt: &Psbt, size: usize) -> Result<Self> {
        // Never export a map that changes meaning when decoded.
        let mut bytes = Vec::with_capacity(size);
        psbt.serialize_to_writer(&mut bytes)
            .map_err(|_| Error::Encoding)?;
        if bytes.len() != size || wire::decode(&bytes)? != *psbt {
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

mod size;

fn preflight(psbt: &Psbt) -> Result<usize> {
    if psbt.inputs.len() != psbt.unsigned_tx.input.len()
        || psbt.outputs.len() != psbt.unsigned_tx.output.len()
        || psbt.version != 0
        || psbt
            .unsigned_tx
            .input
            .iter()
            .any(|i| !i.witness.is_empty() || !i.script_sig.is_empty())
    {
        return Err(Error::Encoding);
    }
    size::measure(psbt)
}

#[cfg(test)]
mod tests;
