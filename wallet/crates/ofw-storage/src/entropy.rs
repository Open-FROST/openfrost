//! Operating-system entropy for `ofw-keyslot`, and the registry of the draws that storage makes.

#![forbid(unsafe_code)]

use ofw_keyslot::{Draw, Entropy, EntropyError};
use ofw_secret::Secret;
use subtle::ConstantTimeEq;

use crate::StorageError;

/// Byte length of a ChaCha20-Poly1305 nonce.
pub const NONCE_LEN: usize = 12;

/// Byte length of a random keychain unlock secret.
pub const UNLOCK_SECRET_LEN: usize = 32;

/// One random draw site of this crate, for the storage draw registry.
///
/// `ofw-keyslot`'s [`Draw`] names the draws inside `ofw-keyslot`. This registry names the draws
/// that storage makes itself, so every draw of a wallet's life has a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageDraw {
    /// The keychain unlock secret, which create stages and then promotes.
    UnlockSecret,
    /// The AEAD nonce of one sealed state write.
    StateNonce,
}

impl StorageDraw {
    /// Every draw site of this crate, in registry order.
    pub const ALL: [StorageDraw; 2] = [StorageDraw::UnlockSecret, StorageDraw::StateNonce];

    /// Returns the domain label that names this draw site in the registry.
    pub const fn label(self) -> &'static str {
        match self {
            StorageDraw::UnlockSecret => "openfrost/storage/v1/draw/unlock-secret",
            StorageDraw::StateNonce => "openfrost/storage/v1/draw/state-nonce",
        }
    }

    /// Returns the number of random bytes drawn at this site.
    pub const fn byte_len(self) -> usize {
        match self {
            StorageDraw::UnlockSecret => UNLOCK_SECRET_LEN,
            StorageDraw::StateNonce => NONCE_LEN,
        }
    }
}

/// The caller's entropy path for storage's own draws.
pub trait StorageEntropy {
    /// Fills `out` with random bytes for `draw`, or fails closed with [`EntropyError`].
    fn fill_storage(&mut self, draw: StorageDraw, out: &mut [u8]) -> Result<(), EntropyError>;
}

/// `OsEntropy` serves both registries through [`ofw_os::random_bytes`].
#[derive(Clone, Copy, Debug, Default)]
pub struct OsEntropy;

/// Fills `out` directly from the operating system's entropy source. Only the two registry
/// entry points call this function.
fn fill_from_os(out: &mut [u8]) -> Result<(), EntropyError> {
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

impl Entropy for OsEntropy {
    fn fill(&mut self, draw: Draw, out: &mut [u8]) -> Result<(), EntropyError> {
        #[cfg(test)]
        trace::record(trace::Site::Keyslot(draw), out.len());
        #[cfg(not(test))]
        let _ = draw;
        fill_from_os(out)
    }
}

impl StorageEntropy for OsEntropy {
    fn fill_storage(&mut self, draw: StorageDraw, out: &mut [u8]) -> Result<(), EntropyError> {
        #[cfg(test)]
        trace::record(trace::Site::Storage(draw), out.len());
        #[cfg(not(test))]
        let _ = draw;
        fill_from_os(out)
    }
}

/// Draws a non-zero 12-byte AEAD nonce from `rng`, failing closed if the source yields zeros.
pub fn draw_nonce(rng: &mut dyn StorageEntropy) -> Result<[u8; NONCE_LEN], StorageError> {
    let mut nonce = [0u8; NONCE_LEN];
    (rng.fill_storage(StorageDraw::StateNonce, &mut nonce)).map_err(|_| StorageError::Entropy)?;
    if bool::from(nonce.ct_eq(&[0u8; NONCE_LEN])) {
        return Err(StorageError::Entropy);
    }
    Ok(nonce)
}

/// Draws a non-zero 32-byte keychain unlock secret from `rng` directly into a wiping [`Secret`].
pub fn draw_unlock_secret(rng: &mut dyn StorageEntropy) -> Result<Secret, StorageError> {
    let mut secret = Secret::zeroed(UNLOCK_SECRET_LEN);
    (rng.fill_storage(StorageDraw::UnlockSecret, secret.as_mut_bytes()))
        .map_err(|_| StorageError::Entropy)?;
    if bool::from(secret.as_bytes().ct_eq(&[0u8; UNLOCK_SECRET_LEN])) {
        return Err(StorageError::Entropy);
    }
    Ok(secret)
}

/// The test-only trace of every draw on the current thread.
#[cfg(test)]
pub(crate) mod trace {
    use std::cell::RefCell;

    use ofw_keyslot::Draw;

    use super::StorageDraw;

    /// One draw site of either registry.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Site {
        /// A draw inside `ofw-keyslot`.
        Keyslot(Draw),
        /// A draw of storage's own registry.
        Storage(StorageDraw),
    }

    thread_local! {
        static LOG: RefCell<Option<Vec<(Site, usize)>>> = const { RefCell::new(None) };
    }

    /// Starts a new trace on this thread.
    pub(crate) fn start() {
        LOG.with(|log| *log.borrow_mut() = Some(Vec::new()));
    }

    /// Records one draw while a trace runs.
    pub(crate) fn record(site: Site, len: usize) {
        LOG.with(|log| (log.borrow_mut().as_mut()).map(|draws| draws.push((site, len))));
    }

    /// Ends the trace and returns every draw, with its site and length.
    pub(crate) fn take() -> Vec<(Site, usize)> {
        LOG.with(|log| log.borrow_mut().take().unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use ofw_keyslot::{Draw, Entropy, EntropyError};

    use super::{
        draw_nonce, draw_unlock_secret, OsEntropy, StorageDraw, StorageEntropy, NONCE_LEN,
        UNLOCK_SECRET_LEN,
    };
    use crate::StorageError;

    /// Answers every storage draw with zeros, or with an error.
    struct FixedEntropy(Result<(), EntropyError>);

    impl StorageEntropy for FixedEntropy {
        fn fill_storage(&mut self, _: StorageDraw, out: &mut [u8]) -> Result<(), EntropyError> {
            out.fill(0);
            self.0
        }
    }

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
        let live = draw_nonce(&mut OsEntropy).expect("os nonce");
        assert_ne!(live, [0u8; NONCE_LEN]);
        let zeros = draw_nonce(&mut FixedEntropy(Ok(())));
        assert_eq!(zeros, Err(StorageError::Entropy));
        let failed = draw_nonce(&mut FixedEntropy(Err(EntropyError)));
        assert_eq!(failed, Err(StorageError::Entropy));
    }

    #[test]
    fn draw_unlock_secret_wipes_on_drop_and_rejects_all_zeros() {
        let mut sec = draw_unlock_secret(&mut OsEntropy).expect("os secret");
        assert_eq!(sec.len(), UNLOCK_SECRET_LEN);
        assert_ne!(sec.as_bytes(), &[0u8; UNLOCK_SECRET_LEN]);
        let hook = sec.record_on_drop();
        drop(sec);
        let snap = hook.lock().unwrap().take().unwrap();
        assert_eq!(snap.bytes, vec![0u8; UNLOCK_SECRET_LEN]);

        let err = draw_unlock_secret(&mut FixedEntropy(Ok(()))).unwrap_err();
        assert_eq!(err, StorageError::Entropy);
    }
}
