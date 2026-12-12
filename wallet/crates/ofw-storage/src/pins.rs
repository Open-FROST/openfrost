//! Persistent [`ofw_tls::PinStore`] adapter backed by an [`OpenedWallet`].

#![forbid(unsafe_code)]

use ofw_tls::{CertPin, PinStore, PinTarget};

use crate::wallet_session::OpenedWallet;

/// Persists TOFU TLS certificate pins into an [`OpenedWallet`]'s sealed state file.
pub struct WalletPinStore<'a> {
    wallet: &'a mut OpenedWallet,
    now_unix: u64,
}

impl<'a> WalletPinStore<'a> {
    pub(crate) fn new(wallet: &'a mut OpenedWallet, now_unix: u64) -> Self {
        Self { wallet, now_unix }
    }
}

impl PinStore for WalletPinStore<'_> {
    fn get_pin(&self, target: &PinTarget) -> Result<Option<CertPin>, String> {
        if self.wallet.is_locked() {
            return Err("the wallet storage session is locked".to_owned());
        }
        Ok(self.wallet.pins().get(target).copied())
    }

    fn record_first_use(&mut self, target: &PinTarget, pin: CertPin) -> Result<(), String> {
        if self.wallet.is_locked() {
            return Err("the wallet storage session is locked".to_owned());
        }
        if self.wallet.pins().contains_key(target) {
            return Err("a pin already exists for this target".to_owned());
        }
        self.wallet
            .set_pin(target.clone(), pin, self.now_unix)
            .map_err(|err| err.to_string())
    }
}
