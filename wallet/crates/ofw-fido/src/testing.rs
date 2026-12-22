//! Test helpers: a scripted entropy path and hex decoding.

use std::collections::{BTreeMap, VecDeque};

use ofw_keyslot::EntropyError;

use crate::{Draw, Entropy, FidoError, PinRetries, Status};

/// The app stops for a blocked PIN and asks the user before the last try.
pub(crate) fn allow_pin(reply: &[u8], confirm_last_try: bool) -> Result<bool, FidoError> {
    let state = PinRetries::parse(reply)?;
    if state.retries == 0 {
        return Err(FidoError::Status(Status::PinBlocked));
    }
    if state.power_cycle == Some(true) {
        return Err(FidoError::Status(Status::PinAuthBlocked));
    }
    Ok(state.retries > 1 || confirm_last_try)
}

/// A `getInfo` answer for tests, encoded in canonical CBOR after a success status.
#[derive(Clone, Debug)]
pub(crate) struct InfoSpec {
    pub(crate) versions: Vec<&'static str>,
    pub(crate) extensions: Option<Vec<&'static str>>,
    pub(crate) aaguid: Vec<u8>,
    pub(crate) options: Vec<(&'static str, bool)>,
    pub(crate) max_msg_size: Option<u64>,
    pub(crate) protocols: Option<Vec<u64>>,
    pub(crate) max_credential_id_length: Option<u64>,
    pub(crate) force_pin_change: Option<bool>,
}

impl InfoSpec {
    /// A YubiKey-like key with a PIN set and no built-in UV.
    pub(crate) fn pin_key() -> Self {
        Self {
            versions: vec!["U2F_V2", "FIDO_2_0", "FIDO_2_1_PRE", "FIDO_2_1"],
            extensions: Some(vec!["credProtect", "hmac-secret", "largeBlobKey"]),
            aaguid: vec![0xee; 16],
            options: vec![
                ("rk", true),
                ("up", true),
                ("clientPin", true),
                ("pinUvAuthToken", true),
                ("makeCredUvNotRqd", true),
            ],
            max_msg_size: Some(1200),
            protocols: Some(vec![2, 1]),
            max_credential_id_length: None,
            force_pin_change: None,
        }
    }

    /// Sets one option, replacing any earlier value.
    pub(crate) fn option(mut self, name: &'static str, value: Option<bool>) -> Self {
        self.options.retain(|(n, _)| *n != name);
        if let Some(value) = value {
            self.options.push((name, value));
        }
        self
    }

    fn field_count(&self) -> usize {
        2 + usize::from(self.extensions.is_some())
            + usize::from(!self.options.is_empty())
            + usize::from(self.max_msg_size.is_some())
            + usize::from(self.protocols.is_some())
            + usize::from(self.max_credential_id_length.is_some())
            + usize::from(self.force_pin_change.is_some())
    }

    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut enc = crate::cbor::Encoder::bare();
        enc.map(self.field_count());
        self.encode_versions_and_extensions(&mut enc);
        enc.int(3).bytes(&self.aaguid);
        self.encode_options(&mut enc);
        if let Some(size) = self.max_msg_size {
            enc.int(5).uint(size);
        }
        if let Some(protocols) = &self.protocols {
            enc.int(6).array(protocols.len());
            protocols.iter().for_each(|p| {
                enc.uint(*p);
            });
        }
        if let Some(limit) = self.max_credential_id_length {
            enc.int(0x08).uint(limit);
        }
        if let Some(force) = self.force_pin_change {
            enc.int(0x0c).bool(force);
        }
        ok(enc.finish())
    }

    fn encode_versions_and_extensions(&self, enc: &mut crate::cbor::Encoder) {
        enc.int(1).array(self.versions.len());
        self.versions.iter().for_each(|v| {
            enc.text(v);
        });
        if let Some(extensions) = &self.extensions {
            enc.int(2).array(extensions.len());
            extensions.iter().for_each(|e| {
                enc.text(e);
            });
        }
    }

    fn encode_options(&self, enc: &mut crate::cbor::Encoder) {
        if !self.options.is_empty() {
            let mut options = self.options.clone();
            options.sort_by(|a, b| a.0.len().cmp(&b.0.len()).then(a.0.cmp(b.0)));
            enc.int(4).map(options.len());
            options.iter().for_each(|(name, value)| {
                enc.text(name).bool(*value);
            });
        }
    }
}

/// Returns the public key of a test key. Test keys are fixed values, not secrets, so the scalar
/// copy that `SecretKey::public_key` makes is harmless here. The expectation fails Clippy if the
/// ban in `clippy.toml` stops firing, as when an `elliptic-curve` upgrade moves the method.
#[expect(clippy::disallowed_methods)]
pub(crate) fn public_key(secret: &p256::SecretKey) -> p256::PublicKey {
    secret.public_key()
}

/// Puts a success status before a CBOR body.
pub(crate) fn ok(body: Vec<u8>) -> Vec<u8> {
    let mut out = vec![crate::ctap::STATUS_OK];
    out.extend(body);
    out
}

/// Decodes test hex, ignoring spaces.
pub(crate) fn hex(text: &str) -> Vec<u8> {
    let compact: String = text.split_whitespace().collect();
    ofw_codec::hex::decode(&compact).expect("test hex")
}

/// An entropy path that hands out queued bytes per draw site, or a counter pattern, and records
/// every draw.
#[derive(Default)]
pub(crate) struct ScriptedEntropy {
    queues: BTreeMap<&'static str, VecDeque<Vec<u8>>>,
    log: Vec<(Draw, usize)>,
    drawn: Vec<(Draw, Vec<u8>)>,
    counter: u8,
    fail_next: bool,
}

impl ScriptedEntropy {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn queue(&mut self, draw: Draw, bytes: Vec<u8>) {
        self.queues
            .entry(draw.label())
            .or_default()
            .push_back(bytes);
    }

    pub(crate) fn fail_next(&mut self) {
        self.fail_next = true;
    }

    pub(crate) fn log(&self) -> &[(Draw, usize)] {
        &self.log
    }

    pub(crate) fn drawn(&self) -> &[(Draw, Vec<u8>)] {
        &self.drawn
    }
}

impl Entropy for ScriptedEntropy {
    fn fill(&mut self, draw: Draw, out: &mut [u8]) -> Result<(), EntropyError> {
        self.log.push((draw, out.len()));
        if std::mem::take(&mut self.fail_next) {
            return Err(EntropyError);
        }
        match self
            .queues
            .get_mut(draw.label())
            .and_then(VecDeque::pop_front)
        {
            Some(bytes) => out.copy_from_slice(&bytes),
            None => {
                self.counter = self.counter.wrapping_add(1);
                for (i, byte) in out.iter_mut().enumerate() {
                    *byte = self.counter ^ (i as u8).wrapping_mul(29) ^ 0x5c;
                }
            }
        }
        self.drawn.push((draw, out.to_vec()));
        Ok(())
    }
}
