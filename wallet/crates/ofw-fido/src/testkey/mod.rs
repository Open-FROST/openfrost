//! A fake CTAP 2.1 security key for tests: `getInfo`, `clientPIN` by PIN and by built-in UV,
//! `makeCredential` and `getAssertion` with `hmac-secret` and `credProtect`.
//!
//! It parses each request with the strict decoder, so every request the crate sends must be
//! canonical CBOR. Its faults bend one answer at a time, and the key signs the bent bytes.

mod answers;
pub(crate) mod crypto;

use p256::ecdsa::SigningKey;
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::{PublicKey, SecretKey};

use crate::cbor::{decode, Encoder, Map, Value};
use crate::ctap::{ERR_PIN_BLOCKED, ERR_PIN_INVALID, ERR_UV_INVALID};
use crate::testing::{ok, InfoSpec};
pub(crate) use crypto::{hmac, sha256};

/// `CTAP1_ERR_INVALID_COMMAND`, the fake key's answer to a command it lacks.
const ERR_INVALID_COMMAND: u8 = 0x01;
/// `CTAP2_ERR_INVALID_SUBCOMMAND`, the fake key's answer to a `clientPIN` subcommand it lacks.
const ERR_INVALID_SUBCOMMAND: u8 = 0x3E;

/// What the fake key saw or derived, for the canary tests.
#[derive(Default, Debug)]
pub(crate) struct Seen {
    pub(crate) shared: Vec<[u8; 64]>,
    /// Each platform key-agreement point that a request carried, in order.
    pub(crate) platforms: Vec<Vec<u8>>,
    pub(crate) pin_hashes: Vec<Vec<u8>>,
    pub(crate) salts: Vec<Vec<u8>>,
    pub(crate) outputs: Vec<[u8; 32]>,
}

/// One answer bent away from the protocol.
#[derive(Default, Clone, Debug)]
pub(crate) struct Faults {
    pub(crate) set_flags: u8,
    pub(crate) clear_flags: u8,
    pub(crate) rp_hash: Option<[u8; 32]>,
    pub(crate) credential_id: Option<Vec<u8>>,
    pub(crate) omit_credential: bool,
    pub(crate) hmac_created: Option<bool>,
    pub(crate) cred_protect: Option<u64>,
    pub(crate) output_len: Option<usize>,
    pub(crate) bad_signature: bool,
    pub(crate) credential_alg: Option<i64>,
    pub(crate) agreement_point: Option<Vec<u8>>,
    /// Replaces the assertion credential's type, and `Some(None)` leaves the type out.
    pub(crate) credential_type: Option<Option<&'static str>>,
}

pub(crate) struct FakeKey {
    pub(crate) info: InfoSpec,
    pub(crate) faults: Faults,
    pub(crate) seen: Seen,
    pub(crate) builtin_uv: bool,
    agreement: SecretKey,
    pin_hash: Option<[u8; 16]>,
    pub(crate) retries: u64,
    pub(crate) power_cycle: Option<bool>,
    pub(crate) uv_retries: u64,
    pub(crate) token: [u8; 32],
    grant: Option<(u64, String)>,
    credential: SigningKey,
    pub(crate) credential_id: Vec<u8>,
    pub(crate) cred_random: [[u8; 32]; 2],
    cred_protect: u64,
    iv: u8,
}

const PUBLIC_KEY: &str = "public-key";
const INITIAL_RETRIES: u64 = 8;
const INITIAL_UV_RETRIES: u64 = 5;

impl FakeKey {
    pub(crate) fn new(info: InfoSpec, pin: Option<&[u8]>) -> Self {
        Self {
            info,
            faults: Faults::default(),
            seen: Seen::default(),
            builtin_uv: true,
            agreement: SecretKey::from_slice(&[0x61; 32]).unwrap(),
            pin_hash: pin.map(|pin| sha256(pin)[..16].try_into().unwrap()),
            retries: INITIAL_RETRIES,
            power_cycle: None,
            uv_retries: INITIAL_UV_RETRIES,
            token: [0x7b; 32],
            grant: None,
            credential: SigningKey::from_slice(&[0x62; 32]).unwrap(),
            credential_id: (0..64).collect(),
            cred_random: [[0xa0; 32], [0xb0; 32]],
            cred_protect: 0,
            iv: 0,
        }
    }

    /// The credential's public key as uncompressed SEC1.
    pub(crate) fn credential_pk(&self) -> [u8; 65] {
        let point = self.credential.verifying_key().to_encoded_point(false);
        point.as_bytes().try_into().unwrap()
    }

    /// The output the key gives for `salt1`, with or without UV.
    pub(crate) fn expected_output(&self, salt1: &[u8], uv: bool) -> [u8; 32] {
        hmac(&self.cred_random[usize::from(uv)], &[salt1])
    }

    pub(crate) fn handle(&mut self, request: &[u8]) -> Vec<u8> {
        let (&command, params) = request.split_first().unwrap();
        if command == 0x04 {
            return self.info.encode();
        }
        let value = decode(params).expect("every request is canonical CBOR");
        let map = value.as_map().expect("every request is a map");
        match command {
            0x06 => self.client_pin(map),
            0x01 => self.make_credential(map),
            0x02 => self.get_assertion(map),
            _ => vec![ERR_INVALID_COMMAND],
        }
    }

    fn next_iv(&mut self) -> [u8; 16] {
        self.iv += 1;
        [self.iv; 16]
    }

    fn decapsulate(&mut self, cose: &Value<'_>) -> [u8; 64] {
        let map = cose.as_map().unwrap();
        assert_eq!(map.int(1).and_then(Value::as_int), Some(2));
        assert_eq!(map.int(3).and_then(Value::as_int), Some(-25));
        let mut point = vec![0x04];
        point.extend_from_slice(map.int(-2).unwrap().as_bytes().unwrap());
        point.extend_from_slice(map.int(-3).unwrap().as_bytes().unwrap());
        let platform = PublicKey::from_sec1_bytes(&point).unwrap();
        self.seen.platforms.push(point);
        let shared = crypto::shared(&self.agreement, &platform);
        self.seen.shared.push(shared);
        shared
    }

    fn client_pin(&mut self, map: Map<'_, '_>) -> Vec<u8> {
        assert_eq!(map.int(1).and_then(Value::as_uint), Some(2), "protocol 2");
        match map.int(2).and_then(Value::as_uint).unwrap() {
            0x01 => {
                let mut enc = Encoder::bare();
                enc.map(1 + usize::from(self.power_cycle.is_some()));
                enc.int(3).uint(self.retries);
                if let Some(needed) = self.power_cycle {
                    enc.int(4).bool(needed);
                }
                ok(enc.finish())
            }
            0x02 => self.key_agreement(),
            0x09 => self.token_by_pin(map),
            0x06 if self.builtin_uv => self.grant_token(map),
            0x06 => {
                self.uv_retries -= 1;
                vec![ERR_UV_INVALID]
            }
            0x07 => {
                let mut enc = Encoder::bare();
                enc.map(1).int(5).uint(self.uv_retries);
                ok(enc.finish())
            }
            _ => vec![ERR_INVALID_SUBCOMMAND],
        }
    }

    fn key_agreement(&mut self) -> Vec<u8> {
        let point = crate::testing::public_key(&self.agreement).to_encoded_point(false);
        let (x, y) = match &self.faults.agreement_point {
            Some(bad) => (bad[1..33].to_vec(), bad[33..].to_vec()),
            None => (point.x().unwrap().to_vec(), point.y().unwrap().to_vec()),
        };
        let mut enc = Encoder::bare();
        enc.map(1).int(1).map(5);
        enc.int(1).int(2).int(3).int(-25).int(-1).int(1);
        enc.int(-2).bytes(&x).int(-3).bytes(&y);
        ok(enc.finish())
    }

    fn token_by_pin(&mut self, map: Map<'_, '_>) -> Vec<u8> {
        if self.retries == 0 {
            return vec![ERR_PIN_BLOCKED];
        }
        let shared = self.decapsulate(map.int(3).unwrap());
        let sent = crypto::decrypt(&shared, map.int(6).unwrap().as_bytes().unwrap()).unwrap();
        self.seen.pin_hashes.push(sent.clone());
        if Some(sent.as_slice()) != self.pin_hash.as_ref().map(|h| h.as_slice()) {
            self.retries -= 1;
            return vec![if self.retries == 0 {
                ERR_PIN_BLOCKED
            } else {
                ERR_PIN_INVALID
            }];
        }
        self.retries = INITIAL_RETRIES;
        self.issue(map, shared)
    }

    fn grant_token(&mut self, map: Map<'_, '_>) -> Vec<u8> {
        let shared = self.decapsulate(map.int(3).unwrap());
        self.issue(map, shared)
    }

    fn issue(&mut self, map: Map<'_, '_>, shared: [u8; 64]) -> Vec<u8> {
        let permissions = map.int(9).and_then(Value::as_uint).unwrap();
        let rp = map.int(10).and_then(Value::as_text).unwrap().to_string();
        self.grant = Some((permissions, rp));
        let iv = self.next_iv();
        let mut enc = Encoder::bare();
        enc.map(1)
            .int(2)
            .bytes(&crypto::encrypt(&shared, iv, &self.token));
        ok(enc.finish())
    }

    /// Checks a `pinUvAuthParam` against the token and its grant, as CTAP 2.1 6.1.2 and 6.2.2 say.
    fn verified(
        &self,
        map: Map<'_, '_>,
        key: i64,
        cdh: &[u8],
        permission: u64,
        rp: &str,
    ) -> Option<bool> {
        let Some(param) = map.int(key) else {
            return Some(false);
        };
        let (granted, granted_rp) = self.grant.as_ref()?;
        let good = param.as_bytes()? == hmac(&self.token, &[cdh]).as_slice()
            && granted & permission != 0
            && granted_rp == rp;
        good.then_some(true)
    }
}
