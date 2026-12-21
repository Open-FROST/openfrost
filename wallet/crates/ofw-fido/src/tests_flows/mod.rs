//! End-to-end unlocks and enrollments against the fake key, and a refusal test for each check.

mod agreement;
mod assertion;
mod attack;
mod canary;
mod creation_errors;
mod credential;
mod exchange;
mod malformed;
mod retries;
mod size;

use ofw_keyslot::{FactorOutput, SecurityKeyParams, TRANSPORT_NFC};

use crate::testing::{allow_pin, InfoSpec, ScriptedEntropy};
use crate::testkey::FakeKey;
use crate::{
    Exchange, FidoError, FidoPin, Info, Permission, Request, RpId, Salt1, UvPath, UvSetting,
};

pub(crate) const PIN: &[u8] = b"4826";
pub(crate) const RP: RpId = RpId::Signer;

/// A fake key on a transport that records every request and answer.
pub(crate) struct Run {
    pub(crate) key: FakeKey,
    pub(crate) rng: ScriptedEntropy,
    pub(crate) confirm_last_try: bool,
    pub(crate) log: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Run {
    pub(crate) fn new(info: InfoSpec) -> Self {
        Self {
            key: FakeKey::new(info, Some(PIN)),
            rng: ScriptedEntropy::new(),
            confirm_last_try: false,
            log: Vec::new(),
        }
    }

    pub(crate) fn send(&mut self, request: &Request) -> Vec<u8> {
        let answer = self.key.handle(request.as_bytes());
        self.log.push((request.as_bytes().to_vec(), answer.clone()));
        answer
    }

    pub(crate) fn info(&mut self) -> Info {
        let answer = self.send(&Info::request());
        Info::parse(&answer).unwrap()
    }

    pub(crate) fn exchange(&mut self, info: &Info) -> Result<Exchange, FidoError> {
        let answer = self.send(&info.key_agreement_request()?);
        Exchange::begin(info, &answer, &mut self.rng)
    }

    /// Runs one exchange up to a token for `permission` by `path`.
    pub(crate) fn token(
        &mut self,
        info: &Info,
        path: UvPath,
        permission: Permission,
    ) -> Result<Exchange, FidoError> {
        let exchange = self.exchange(info)?;
        let (exchange, request) = match path {
            UvPath::Pin => {
                let pin = FidoPin::from_bytes(PIN).unwrap();
                exchange.pin_token_request(&pin, permission, RP, &mut self.rng)?
            }
            UvPath::BuiltIn => exchange.uv_token_request(permission, RP)?,
        };
        let answer = self.send(&request);
        exchange.accept_token(&answer)
    }

    /// Returns the output for a test that expects a completed unlock.
    pub(crate) fn unlocked(
        &mut self,
        entry: &SecurityKeyParams,
        path: Option<UvPath>,
        salt1: &Salt1,
    ) -> FactorOutput {
        self.unlock(entry, path, salt1)
            .unwrap()
            .expect("user declined the last PIN try")
    }

    /// Returns None if the user declines the last PIN try.
    pub(crate) fn unlock(
        &mut self,
        entry: &SecurityKeyParams,
        path: Option<UvPath>,
        salt1: &Salt1,
    ) -> Result<Option<FactorOutput>, FidoError> {
        let confirmed = std::mem::take(&mut self.confirm_last_try);
        let info = self.info();
        info.check_entry(entry, RP)?;
        if path == Some(UvPath::Pin) {
            let answer = self.send(&info.pin_retries_request()?);
            if !allow_pin(&answer, confirmed)? {
                return Ok(None);
            }
        }
        let exchange = match path {
            Some(path) => self.token(&info, path, Permission::GetAssertion)?,
            None => self.exchange(&info)?,
        };
        let (request, pending) = exchange.assertion(entry, RP, salt1, &mut self.rng)?;
        let answer = self.send(&request);
        pending.finish(&answer).map(Some)
    }

    /// Runs enrollment's credential step on the key's preferred path.
    pub(crate) fn enroll(&mut self, setting: UvSetting) -> Result<SecurityKeyParams, FidoError> {
        let info = self.info();
        let slot = ofw_keyslot::SlotId::new([0x51; 16]);
        let (request, pending) = match info.check_enrollment(setting, RP)? {
            Some(path) => {
                let exchange = self.token(&info, path, Permission::MakeCredential)?;
                exchange.credential(setting, RP, slot, &mut self.rng)?
            }
            None => crate::Creation::tokenless(&info, RP, slot, &mut self.rng)?,
        };
        let answer = self.send(&request);
        pending.finish(&answer, TRANSPORT_NFC)
    }
}

/// Copies a factor output's bytes, for comparison.
pub(crate) fn bytes(mut output: FactorOutput) -> [u8; 32] {
    output.as_mut_bytes().try_into().unwrap()
}

pub(crate) fn salt1() -> Salt1 {
    Salt1::from_bytes(&[0x3c; 32])
}
