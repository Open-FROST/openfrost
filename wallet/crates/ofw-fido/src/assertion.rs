//! `authenticatorGetAssertion` with `hmac-secret`: an unlock's last command, and the factor
//! output it yields after design 24's checks.

use core::fmt;
use ofw_keyslot::{FactorOutput, FidoUv, SecurityKeyParams};
use p256::ecdsa::signature::DigestVerifier;
use p256::ecdsa::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};

use crate::auth_data::{AuthData, FLAG_ED, FLAG_UP, FLAG_UV};
use crate::cbor::{Encoder, Map};
use crate::cose::{self, credential_key, ALG_KEY_AGREEMENT, POINT_LEN};
use crate::ctap::{self, Permission, Request, RpId, CMD_GET_ASSERTION, HASH_LEN, PUBLIC_KEY};
use crate::entropy::{Draw, Entropy};
use crate::error::FidoError;
use crate::exchange::{Exchange, Parts};
use crate::proto::{SharedSecret, IV_LEN, MAC_LEN, PROTOCOL_TWO};
use crate::salt::{Salt1, SALT1_LEN};

const KEY_RP_ID: i64 = 0x01;
const KEY_CLIENT_DATA_HASH: i64 = 0x02;
const KEY_ALLOW_LIST: i64 = 0x03;
const KEY_EXTENSIONS: i64 = 0x04;
const KEY_OPTIONS: i64 = 0x05;
const KEY_PIN_UV_AUTH_PARAM: i64 = 0x06;
const KEY_PIN_UV_AUTH_PROTOCOL: i64 = 0x07;

const HMAC_KEY_AGREEMENT: i64 = 0x01;
const HMAC_SALT_ENC: i64 = 0x02;
const HMAC_SALT_AUTH: i64 = 0x03;
const HMAC_PROTOCOL: i64 = 0x04;

const RESPONSE_CREDENTIAL: i64 = 0x01;
const RESPONSE_AUTH_DATA: i64 = 0x02;
const RESPONSE_SIGNATURE: i64 = 0x03;

pub(crate) const EXT_HMAC_SECRET: &str = "hmac-secret";

/// Bytes of one encrypted salt or output: an IV, then 32 bytes.
pub(crate) const HMAC_ENC_LEN: usize = IV_LEN + SALT1_LEN;

/// The public parts of an assertion request, which also fix its length.
struct Fields<'a> {
    rp: RpId,
    client_data_hash: &'a [u8; HASH_LEN],
    credential_id: &'a [u8],
    platform: &'a [u8; POINT_LEN],
    salt_enc: &'a [u8],
    salt_auth: &'a [u8; MAC_LEN],
    pin_uv_auth_param: Option<&'a [u8; MAC_LEN]>,
}

/// An assertion sent to the key, waiting for its answer.
pub struct Assertion {
    shared: SharedSecret,
    rp: RpId,
    client_data_hash: [u8; HASH_LEN],
    uv: bool,
    credential_id: Vec<u8>,
    credential_key: VerifyingKey,
}

impl fmt::Debug for Assertion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Assertion(..)")
    }
}

impl Exchange {
    /// Builds the unlock's `getAssertion` for one security key factor, and ends the exchange.
    ///
    /// With UV on, the exchange must hold a `ga` token. With UV off, it must hold no token. The
    /// token is wiped once `pinUvAuthParam` is made.
    pub fn assertion(
        self,
        entry: &SecurityKeyParams,
        rp: RpId,
        salt1: &Salt1,
        rng: &mut dyn Entropy,
    ) -> Result<(Request, Assertion), FidoError> {
        let mut parts = self.into_parts()?;
        let uv = check_unlock(&parts, entry, rp)?;
        let credential_key = credential_key(&entry.credential_pk)?;
        let mut client_data_hash = [0u8; HASH_LEN];
        rng.fill(Draw::FidoClientDataHash, &mut client_data_hash)?;
        let request = parts.assertion_request(entry, rp, &client_data_hash, salt1, rng)?;
        let pending = Assertion {
            shared: parts.shared,
            rp,
            client_data_hash,
            uv,
            credential_id: entry.credential_id.clone(),
            credential_key,
        };
        Ok((request, pending))
    }
}

impl Parts {
    fn assertion_request(
        &mut self,
        entry: &SecurityKeyParams,
        rp: RpId,
        client_data_hash: &[u8; HASH_LEN],
        salt1: &Salt1,
        rng: &mut dyn Entropy,
    ) -> Result<Request, FidoError> {
        let salt_enc = self.shared.encrypt(salt1.as_bytes(), rng)?;
        let pin_uv_auth_param = self
            .token
            .take()
            .map(|token| token.authenticate(client_data_hash));
        encode(&Fields {
            rp,
            client_data_hash,
            credential_id: &entry.credential_id,
            platform: &self.platform,
            salt_enc: &salt_enc,
            salt_auth: &self.shared.authenticate(&salt_enc),
            pin_uv_auth_param: pin_uv_auth_param.as_ref(),
        })
        .within(self.info.max_msg_size())
    }
}

/// Checks the entry against the key, and the token against the entry's UV state and the RP id.
/// Returns whether the factor needs UV.
fn check_unlock(parts: &Parts, entry: &SecurityKeyParams, rp: RpId) -> Result<bool, FidoError> {
    parts.info.check_entry(entry, rp)?;
    let uv = entry.uv != FidoUv::Off;
    match (&parts.token, uv) {
        (None, false) => {}
        (Some(_), false) => return Err(FidoError::TokenUnexpected),
        (None, true) => return Err(FidoError::TokenMissing),
        (Some(token), true) if token.serves(Permission::GetAssertion, rp) => {}
        (Some(_), true) => return Err(FidoError::WrongToken),
    }
    Ok(uv)
}

impl Assertion {
    /// Checks the key's answer as design 24 says, and only then decrypts the factor output.
    pub fn finish(self, response: &[u8]) -> Result<FactorOutput, FidoError> {
        let body = ctap::response_map(response)?;
        let answer = read_answer(ctap::top(&body))?;
        if answer
            .credential_id
            .is_some_and(|id| id != self.credential_id.as_slice())
        {
            return Err(FidoError::CredentialMismatch);
        }
        let output = self.check(&AuthData::parse(answer.auth_data)?)?;
        verify_es256(
            &self.credential_key,
            &[answer.auth_data, &self.client_data_hash],
            answer.signature,
        )?;
        let mut factor = FactorOutput::zeroed();
        self.shared
            .decrypt(output, factor.as_mut_bytes(), "hmac-secret")?;
        Ok(factor)
    }

    /// Checks the authenticator data and returns the encrypted output.
    fn check<'a>(&self, auth: &AuthData<'a>) -> Result<&'a [u8], FidoError> {
        if auth.attested.is_some() {
            return Err(FidoError::AttestedData);
        }
        if auth.rp_id_hash != self.rp.hash() {
            return Err(FidoError::RpIdMismatch);
        }
        if !auth.has(FLAG_UP) {
            return Err(FidoError::NoUserPresence);
        }
        if auth.has(FLAG_UV) != self.uv {
            return Err(FidoError::UvMismatch);
        }
        auth.check_device_bound()?;
        if !auth.has(FLAG_ED) {
            return Err(FidoError::NoExtensions);
        }
        let extensions = auth.extensions.as_ref().and_then(|e| e.as_map());
        extensions
            .and_then(|map| map.text(EXT_HMAC_SECRET))
            .and_then(|value| value.as_bytes())
            .filter(|output| output.len() == HMAC_ENC_LEN)
            .ok_or(FidoError::HmacSecret)
    }
}

/// The parts of an assertion answer that the checks read.
struct Answer<'a> {
    credential_id: Option<&'a [u8]>,
    auth_data: &'a [u8],
    signature: &'a [u8],
}

/// CTAP 2.1 section 6.2.2 permits omission because our allowList always contains just one id.
/// A present descriptor still has to name a public-key credential.
fn response_id<'a>(map: Map<'_, 'a>) -> Result<Option<&'a [u8]>, FidoError> {
    let Some(value) = map.int(RESPONSE_CREDENTIAL) else {
        return Ok(None);
    };
    let credential = ctap::map(value, "credential")?;
    if credential.text("type").and_then(|v| v.as_text()) != Some(PUBLIC_KEY) {
        return Err(FidoError::Malformed("credential"));
    }
    let id = credential
        .text("id")
        .ok_or(FidoError::Malformed("credential"))?;
    ctap::bytes(id, "credential").map(Some)
}

fn read_answer<'a>(map: Map<'_, 'a>) -> Result<Answer<'a>, FidoError> {
    let field = |key, name| ctap::bytes(ctap::field(map, key, name)?, name);
    Ok(Answer {
        credential_id: response_id(map)?,
        auth_data: field(RESPONSE_AUTH_DATA, "authData")?,
        signature: field(RESPONSE_SIGNATURE, "signature")?,
    })
}

/// Verifies an ES256 signature in strict DER over the concatenated `parts`.
pub(crate) fn verify_es256(
    key: &VerifyingKey,
    parts: &[&[u8]],
    der: &[u8],
) -> Result<(), FidoError> {
    let signature = Signature::from_der(der).map_err(|_| FidoError::BadSignature)?;
    let digest = parts
        .iter()
        .fold(Sha256::new(), |hasher, part| hasher.chain_update(part));
    key.verify_digest(digest, &signature)
        .map_err(|_| FidoError::BadSignature)
}

/// Returns the length of an unlock's assertion request for a credential id of `id_len` bytes.
pub(crate) fn request_len(rp: RpId, id_len: usize, uv: bool) -> usize {
    let id = vec![0u8; id_len];
    encode(&Fields {
        rp,
        client_data_hash: &[0; HASH_LEN],
        credential_id: &id,
        platform: &[0; POINT_LEN],
        salt_enc: &[0; HMAC_ENC_LEN],
        salt_auth: &[0; MAC_LEN],
        pin_uv_auth_param: uv.then_some(&[0; MAC_LEN]),
    })
    .as_bytes()
    .len()
}

fn encode(fields: &Fields<'_>) -> Request {
    let mut enc = Encoder::command(CMD_GET_ASSERTION);
    enc.map(if fields.pin_uv_auth_param.is_some() {
        7
    } else {
        5
    });
    enc.int(KEY_RP_ID).text(fields.rp.as_str());
    enc.int(KEY_CLIENT_DATA_HASH).bytes(fields.client_data_hash);
    enc.int(KEY_ALLOW_LIST).array(1).map(2);
    enc.text("id").bytes(fields.credential_id);
    enc.text("type").text(PUBLIC_KEY);
    enc.int(KEY_EXTENSIONS).map(1).text(EXT_HMAC_SECRET).map(4);
    enc.int(HMAC_KEY_AGREEMENT);
    cose::encode(&mut enc, fields.platform, ALG_KEY_AGREEMENT);
    enc.int(HMAC_SALT_ENC).bytes(fields.salt_enc);
    enc.int(HMAC_SALT_AUTH).bytes(fields.salt_auth);
    enc.int(HMAC_PROTOCOL).uint(PROTOCOL_TWO);
    enc.int(KEY_OPTIONS).map(1).text("up").bool(true);
    if let Some(param) = fields.pin_uv_auth_param {
        enc.int(KEY_PIN_UV_AUTH_PARAM).bytes(param);
        enc.int(KEY_PIN_UV_AUTH_PROTOCOL).uint(PROTOCOL_TWO);
    }
    Request::new(enc.finish())
}
