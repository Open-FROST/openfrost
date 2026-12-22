//! `salt1`, the `hmac-secret` input that makes a security key factor's output (design 24).

use core::fmt;
use ofw_keyslot::{Salt, SlotId, StoreId};
use ofw_secret::Secret;
use sha2::digest::generic_array::GenericArray;
use sha2::{Digest, Sha256};

use crate::wipe::Wiped;

/// Domain label `L_fido` of design 24, the security key salt.
pub(crate) const L_FIDO: &[u8] = b"openfrost/keyslot/v1/fido-salt";

/// The one 0x00 that design 24 puts after every label.
const LABEL_SEP: u8 = 0x00;

/// Bytes of `salt1`, which `hmac-secret` requires.
pub const SALT1_LEN: usize = 32;

/// `salt1 = SHA-256(L_fido || 0x00 || store_id || slot_id || salt)`, in a wiping buffer.
///
/// Its inputs are public, but only Rust ever holds `salt1` in plain form. The transport sees it
/// encrypted as `saltEnc`.
pub struct Salt1(Secret);

impl fmt::Debug for Salt1 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Salt1(..)")
    }
}

impl Salt1 {
    /// Derives `salt1` for one security key factor of one slot.
    pub fn derive(store_id: StoreId, slot_id: SlotId, salt: Salt) -> Self {
        let mut out = Secret::zeroed(SALT1_LEN);
        // The final hash state equals salt1, so the state stays in a guard and finishes in place.
        let mut guard = Wiped::new("Salt1Sha256");
        let hasher = guard.put(Sha256::new());
        for part in [
            L_FIDO,
            &[LABEL_SEP],
            store_id.as_bytes(),
            slot_id.as_bytes(),
            salt.as_bytes(),
        ] {
            Digest::update(hasher, part);
        }
        hasher.finalize_into_reset(GenericArray::from_mut_slice(out.as_mut_bytes()));
        Self(out)
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }

    #[cfg(test)]
    pub(crate) fn from_bytes(bytes: &[u8; SALT1_LEN]) -> Self {
        Self(Secret::from_bytes(bytes))
    }

    #[cfg(test)]
    pub(crate) fn record_on_drop(&mut self) -> ofw_secret::DropHook {
        self.0.record_on_drop()
    }
}
