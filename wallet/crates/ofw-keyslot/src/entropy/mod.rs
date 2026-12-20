//! Caller-supplied randomness and the single-use HPKE ephemeral RNG adapter.

use core::fmt;
use ofw_secret::Secret;
use rand_core::{CryptoRng, RngCore};

/// Byte length of every random identifier draw.
pub(crate) const ID_DRAW_LEN: usize = 16;

/// Byte length of every 256-bit key, salt and ephemeral material draw.
pub(crate) const SECRET_DRAW_LEN: usize = 32;

/// Fixed panic text for any misuse of [`EphemeralRng`], carrying no key bytes.
const EPHEMERAL_MISUSE: &str = "ephemeral RNG supports only one 32-byte fill";

/// One draw site of this crate, for the entropy module's registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Draw {
    /// Store identifier drawn when creating a new store.
    StoreId,
    /// Input keying material for the store's HPKE sender key pair.
    SenderKey,
    /// Master key drawn at store creation and at each re-key.
    MasterKey,
    /// Phone chip-binding identifier drawn at creation and at each re-key.
    BindingId,
    /// Slot identifier drawn when enrolling a new slot.
    SlotId,
    /// Per-factor salt drawn when enrolling a new slot.
    FactorSalt,
    /// Secret stored under a desktop keychain factor's account.
    KeychainSecret,
    /// Per-seal salt `r` drawn when sealing the slot set.
    SlotSetR,
    /// Ephemeral input keying material drawn for one HPKE wrap.
    WrapEphemeral,
}

impl Draw {
    /// Every draw site in this crate, in registry order.
    pub const ALL: [Draw; 9] = [
        Draw::StoreId,
        Draw::SenderKey,
        Draw::MasterKey,
        Draw::BindingId,
        Draw::SlotId,
        Draw::FactorSalt,
        Draw::KeychainSecret,
        Draw::SlotSetR,
        Draw::WrapEphemeral,
    ];

    /// Domain label that identifies this draw site in the entropy module.
    pub const fn label(self) -> &'static str {
        match self {
            Draw::StoreId => "openfrost/keyslot/v1/draw/store-id",
            Draw::SenderKey => "openfrost/keyslot/v1/draw/sender-key",
            Draw::MasterKey => "openfrost/keyslot/v1/draw/master-key",
            Draw::BindingId => "openfrost/keyslot/v1/draw/binding-id",
            Draw::SlotId => "openfrost/keyslot/v1/draw/slot-id",
            Draw::FactorSalt => "openfrost/keyslot/v1/draw/factor-salt",
            Draw::KeychainSecret => "openfrost/keyslot/v1/draw/keychain-secret",
            Draw::SlotSetR => "openfrost/keyslot/v1/draw/slot-set-r",
            Draw::WrapEphemeral => "openfrost/keyslot/v1/draw/wrap-ephemeral",
        }
    }

    /// Number of random bytes drawn at this site.
    pub const fn byte_len(self) -> usize {
        match self {
            Draw::StoreId | Draw::BindingId | Draw::SlotId => ID_DRAW_LEN,
            Draw::SenderKey
            | Draw::MasterKey
            | Draw::FactorSalt
            | Draw::KeychainSecret
            | Draw::SlotSetR
            | Draw::WrapEphemeral => SECRET_DRAW_LEN,
        }
    }
}

/// Failure reported by the caller's entropy path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntropyError;

impl fmt::Display for EntropyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the entropy source failed")
    }
}

impl std::error::Error for EntropyError {}

/// The caller's entropy path, supplied by the phone's entropy session or `ofw-os` on the desktop.
pub trait Entropy {
    /// Fills `out` with random bytes for `draw`, or fails closed with [`EntropyError`].
    fn fill(&mut self, draw: Draw, out: &mut [u8]) -> Result<(), EntropyError>;
}

/// Draws a public fixed-size byte array from `rng`.
pub(crate) fn draw_array<const N: usize>(
    rng: &mut dyn Entropy,
    draw: Draw,
) -> Result<[u8; N], EntropyError> {
    let mut out = [0u8; N];
    rng.fill(draw, &mut out)?;
    Ok(out)
}

/// Allocates a [`Secret`] of length `len` and fills the buffer from `rng`.
pub(crate) fn draw_secret(
    rng: &mut dyn Entropy,
    draw: Draw,
    len: usize,
) -> Result<Secret, EntropyError> {
    // Allocate the wiping container before calling the fallible entropy source.
    let mut secret = Secret::zeroed(len);
    rng.fill(draw, secret.as_mut_bytes())?;
    Ok(secret)
}

/// This adapter hands one pre-drawn 32-byte ephemeral IKM to `hpke` through `rand_core`.
///
/// `hpke` 0.13.0's `Kem::gen_keypair` makes one 32-byte `fill_bytes` call and then runs
/// deterministic `derive_keypair`. Any `hpke` upgrade must re-check that behavior, because this
/// adapter panics on any second call or any other length.
pub(crate) struct EphemeralRng {
    ikm: Secret,
    used: bool,
}

impl EphemeralRng {
    pub(crate) fn draw(rng: &mut dyn Entropy) -> Result<Self, EntropyError> {
        let ikm = draw_secret(rng, Draw::WrapEphemeral, SECRET_DRAW_LEN)?;
        Ok(Self { ikm, used: false })
    }

    #[cfg(test)]
    pub(crate) fn record_on_drop(&mut self) -> ofw_secret::DropHook {
        self.ikm.record_on_drop()
    }
}

impl fmt::Debug for EphemeralRng {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("EphemeralRng(..)")
    }
}

impl RngCore for EphemeralRng {
    fn next_u32(&mut self) -> u32 {
        panic!("{EPHEMERAL_MISUSE}")
    }

    fn next_u64(&mut self) -> u64 {
        panic!("{EPHEMERAL_MISUSE}")
    }

    fn fill_bytes(&mut self, dst: &mut [u8]) {
        if self.used || dst.len() != SECRET_DRAW_LEN {
            panic!("{EPHEMERAL_MISUSE}");
        }
        dst.copy_from_slice(self.ikm.as_bytes());
        self.ikm.clear();
        self.used = true;
    }
}

impl CryptoRng for EphemeralRng {}

#[cfg(test)]
mod tests;
