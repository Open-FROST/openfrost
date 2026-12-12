//! Operating-system entropy adapter for `ofw-keyslot` and sealed-state nonces.

#![forbid(unsafe_code)]

use ofw_keyslot::{Draw, Entropy, EntropyError};
use ofw_secret::Secret;
use subtle::ConstantTimeEq;

use crate::StorageError;

/// Byte length of a ChaCha20-Poly1305 nonce.
pub const NONCE_LEN: usize = 12;

/// Byte length of a random keychain unlock secret.
pub const UNLOCK_SECRET_LEN: usize = 32;

/// `OsEntropy` satisfies [`ofw_keyslot::Entropy`] through [`ofw_os::random_bytes`].
#[derive(Clone, Copy, Debug, Default)]
pub struct OsEntropy;

impl OsEntropy {
    /// Fills `out` directly from the operating system's entropy source.
    pub fn fill_bytes(out: &mut [u8]) -> Result<(), EntropyError> {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            ofw_os::random_bytes(out).map_err(|_| EntropyError)
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            let _ = out;
            Err(EntropyError)
        }
    }
}

impl Entropy for OsEntropy {
    fn fill(&mut self, _draw: Draw, out: &mut [u8]) -> Result<(), EntropyError> {
        Self::fill_bytes(out)
    }
}

/// Draws a non-zero 12-byte AEAD nonce using `fill`, failing closed if the source yields zeros.
pub fn draw_nonce(
    mut fill: impl FnMut(&mut [u8]) -> Result<(), EntropyError>,
) -> Result<[u8; NONCE_LEN], StorageError> {
    let mut nonce = [0u8; NONCE_LEN];
    fill(&mut nonce).map_err(|_| StorageError::Entropy)?;
    if bool::from(nonce.ct_eq(&[0u8; NONCE_LEN])) {
        return Err(StorageError::Entropy);
    }
    Ok(nonce)
}

/// Draws a non-zero 32-byte random secret directly into a wiping [`Secret`].
pub fn draw_secret_32(
    mut fill: impl FnMut(&mut [u8]) -> Result<(), EntropyError>,
) -> Result<Secret, StorageError> {
    let mut secret = Secret::zeroed(UNLOCK_SECRET_LEN);
    fill(secret.as_mut_bytes()).map_err(|_| StorageError::Entropy)?;
    if bool::from(secret.as_bytes().ct_eq(&[0u8; UNLOCK_SECRET_LEN])) {
        return Err(StorageError::Entropy);
    }
    Ok(secret)
}

#[cfg(test)]
mod tests {
    use ofw_keyslot::{Draw, Entropy, EntropyError};

    use super::{draw_nonce, draw_secret_32, OsEntropy, NONCE_LEN, UNLOCK_SECRET_LEN};
    use crate::StorageError;

    #[test]
    fn os_entropy_fills_non_zero_bytes() {
        let mut rng = OsEntropy;
        let mut a = [0u8; 32];
        let mut b = [0u8; 32];
        rng.fill(Draw::MasterKey, &mut a).expect("first draw");
        rng.fill(Draw::MasterKey, &mut b).expect("second draw");
        assert_ne!(a, [0u8; 32]);
        assert_ne!(a, b);
    }

    #[test]
    fn draw_nonce_accepts_non_zero_and_rejects_zeros_or_errors() {
        let live = draw_nonce(OsEntropy::fill_bytes).expect("os nonce");
        assert_ne!(live, [0u8; NONCE_LEN]);
        assert_eq!(
            draw_nonce(|buf| {
                buf.fill(0);
                Ok(())
            }),
            Err(StorageError::Entropy)
        );
        assert_eq!(
            draw_nonce(|_| Err(EntropyError)),
            Err(StorageError::Entropy)
        );
    }

    #[test]
    fn draw_secret_32_wipes_on_drop_and_rejects_all_zeros() {
        let mut sec = draw_secret_32(OsEntropy::fill_bytes).expect("os secret");
        assert_eq!(sec.len(), UNLOCK_SECRET_LEN);
        assert_ne!(sec.as_bytes(), &[0u8; UNLOCK_SECRET_LEN]);
        let hook = sec.record_on_drop();
        drop(sec);
        let snap = hook.lock().unwrap().take().unwrap();
        assert_eq!(snap.bytes, vec![0u8; UNLOCK_SECRET_LEN]);

        let err = draw_secret_32(|buf| {
            buf.fill(0);
            Ok(())
        })
        .unwrap_err();
        assert_eq!(err, StorageError::Entropy);
    }
}
