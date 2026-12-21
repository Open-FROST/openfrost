//! `authenticatorMakeCredential`: enrollment's new credential, checked as design 24 says, and
//! the factor entry it yields.

use core::fmt;
use ofw_keyslot::{FidoUv, SecurityKeyParams, SlotId, TRANSPORT_NFC, TRANSPORT_USB};

use crate::assertion::{self, EXT_HMAC_SECRET};
use crate::auth_data::{AuthData, FLAG_ED, FLAG_UP};
use crate::cbor::{Encoder, Map};
use crate::cose::{self, ALG_ES256};
use crate::ctap::{self, Permission, Request, RpId, CMD_MAKE_CREDENTIAL, HASH_LEN, PUBLIC_KEY};
use crate::entropy::{Draw, Entropy};
use crate::error::FidoError;
use crate::exchange::{Exchange, Token};
use crate::info::Info;
use crate::proto::{MAC_LEN, PROTOCOL_TWO};

const KEY_CLIENT_DATA_HASH: i64 = 0x01;
const KEY_RP: i64 = 0x02;
const KEY_USER: i64 = 0x03;
const KEY_PUB_KEY_CRED_PARAMS: i64 = 0x04;
const KEY_EXTENSIONS: i64 = 0x06;
const KEY_OPTIONS: i64 = 0x07;
const KEY_PIN_UV_AUTH_PARAM: i64 = 0x08;
const KEY_PIN_UV_AUTH_PROTOCOL: i64 = 0x09;

const RESPONSE_FMT: i64 = 0x01;
const RESPONSE_AUTH_DATA: i64 = 0x02;
const RESPONSE_ATT_STMT: i64 = 0x03;

const EXT_CRED_PROTECT: &str = "credProtect";
const RP_NAME: &str = "OpenFROST";
const USER_NAME: &str = "keyslot";

/// `credProtect` level 3, `userVerificationRequired`, for a factor that needs UV.
pub(crate) const CRED_PROTECT_UV_REQUIRED: u64 = 3;
/// `credProtect` level 2, `userVerificationOptionalWithCredentialIDList`, for a factor without UV.
pub(crate) const CRED_PROTECT_WITH_ID_LIST: u64 = 2;

/// The UV setting the user picks for a new security key factor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UvSetting {
    /// Every unlock needs the FIDO PIN or the key's built-in UV.
    On,
    /// Holding the key is enough, with a touch or a tap for presence.
    Off,
}

/// A credential request sent to the key, waiting for its answer.
pub struct Creation {
    rp: RpId,
    uv: FidoUv,
    cred_protect: u64,
    max_msg_size: usize,
}

impl fmt::Debug for Creation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Creation(..)")
    }
}

impl Exchange {
    /// Builds enrollment's `makeCredential` with an `mc` token from the key's preferred path, and
    /// ends the exchange. The token is wiped once `pinUvAuthParam` is made.
    pub fn credential(
        self,
        setting: UvSetting,
        rp: RpId,
        slot_id: SlotId,
        rng: &mut dyn Entropy,
    ) -> Result<(Request, Creation), FidoError> {
        let parts = self.into_parts()?;
        let token = parts.token.ok_or(FidoError::TokenMissing)?;
        if !token.serves(Permission::MakeCredential, rp)
            || parts.info.creation_path()? != Some(token.path())
        {
            return Err(FidoError::WrongToken);
        }
        let uv = match setting {
            UvSetting::On => token.path().uv(),
            UvSetting::Off if parts.info.always_uv() => return Err(FidoError::AlwaysUv),
            UvSetting::Off => FidoUv::Off,
        };
        Creation::start(&parts.info, Some(&token), uv, rp, slot_id, rng)
    }
}

impl Creation {
    /// Builds `makeCredential` with no token, for a key with no usable token path. Such a factor
    /// has UV off.
    pub fn tokenless(
        info: &Info,
        rp: RpId,
        slot_id: SlotId,
        rng: &mut dyn Entropy,
    ) -> Result<(Request, Self), FidoError> {
        if info.creation_path()?.is_some() {
            return Err(FidoError::TokenMissing);
        }
        Self::start(info, None, FidoUv::Off, rp, slot_id, rng)
    }

    fn start(
        info: &Info,
        token: Option<&Token>,
        uv: FidoUv,
        rp: RpId,
        slot_id: SlotId,
        rng: &mut dyn Entropy,
    ) -> Result<(Request, Self), FidoError> {
        let mut client_data_hash = [0u8; HASH_LEN];
        rng.fill(Draw::FidoClientDataHash, &mut client_data_hash)?;
        let param = token.map(|token| token.authenticate(&client_data_hash));
        let cred_protect = cred_protect(uv);
        let fields = Fields {
            client_data_hash: &client_data_hash,
            rp,
            slot_id,
            cred_protect,
            rk: info.lists_rk(),
            pin_uv_auth_param: param.as_ref(),
        };
        let request = encode(&fields).within(info.max_msg_size())?;
        let creation = Self {
            rp,
            uv,
            cred_protect,
            max_msg_size: info.max_msg_size(),
        };
        Ok((request, creation))
    }

    /// Checks the key's answer and returns the factor entry. `transports` names the links the
    /// key works over: bit 0 NFC, bit 1 USB.
    pub fn finish(self, response: &[u8], transports: u8) -> Result<SecurityKeyParams, FidoError> {
        if transports == 0 || transports & !(TRANSPORT_NFC | TRANSPORT_USB) != 0 {
            return Err(FidoError::BadTransports);
        }
        let body = ctap::response_map(response)?;
        let auth = AuthData::parse(read_answer(ctap::top(&body))?)?;
        self.check_flags(&auth)?;
        self.check_extensions(&auth)?;
        let attested = auth.attested.as_ref().ok_or(FidoError::AttestedData)?;
        let key = cose::parse_p256(&attested.credential_key, ALG_ES256)
            .ok_or(FidoError::BadCredentialKey)?;
        let uv_on = self.uv != FidoUv::Off;
        if assertion::request_len(self.rp, attested.credential_id.len(), uv_on) > self.max_msg_size
        {
            return Err(FidoError::RequestTooLarge);
        }
        Ok(SecurityKeyParams {
            uv: self.uv,
            transports,
            aaguid: attested.aaguid,
            credential_pk: cose::sec1(&key),
            credential_id: attested.credential_id.to_vec(),
        })
    }

    fn check_flags(&self, auth: &AuthData<'_>) -> Result<(), FidoError> {
        if auth.rp_id_hash != self.rp.hash() {
            return Err(FidoError::RpIdMismatch);
        }
        if !auth.has(FLAG_UP) {
            return Err(FidoError::NoUserPresence);
        }
        if !auth.has(FLAG_ED) {
            return Err(FidoError::NoExtensions);
        }
        auth.check_device_bound()
    }

    fn check_extensions(&self, auth: &AuthData<'_>) -> Result<(), FidoError> {
        let extensions = auth.extensions.as_ref().and_then(|e| e.as_map());
        let value = |name| extensions.and_then(|map| map.text(name));
        if value(EXT_HMAC_SECRET).and_then(|v| v.as_bool()) != Some(true) {
            return Err(FidoError::HmacSecret);
        }
        if value(EXT_CRED_PROTECT).and_then(|v| v.as_uint()) != Some(self.cred_protect) {
            return Err(FidoError::CredProtectMismatch);
        }
        Ok(())
    }
}

/// Returns the `credProtect` level for a factor's UV state. Level 3 makes the key deny the
/// credential to any request without UV.
fn cred_protect(uv: FidoUv) -> u64 {
    match uv {
        FidoUv::Off => CRED_PROTECT_WITH_ID_LIST,
        FidoUv::Pin | FidoUv::BuiltIn => CRED_PROTECT_UV_REQUIRED,
    }
}

/// Reads a credential answer's authenticator data, after checking that `fmt` is text and
/// `attStmt` is a map. The app has no roots, so it checks the statement no further.
fn read_answer<'a>(map: Map<'_, 'a>) -> Result<&'a [u8], FidoError> {
    ctap::field(map, RESPONSE_FMT, "fmt")?
        .as_text()
        .ok_or(FidoError::Malformed("fmt"))?;
    ctap::map(ctap::field(map, RESPONSE_ATT_STMT, "attStmt")?, "attStmt")?;
    ctap::bytes(
        ctap::field(map, RESPONSE_AUTH_DATA, "authData")?,
        "authData",
    )
}

struct Fields<'a> {
    client_data_hash: &'a [u8; HASH_LEN],
    rp: RpId,
    slot_id: SlotId,
    cred_protect: u64,
    rk: bool,
    pin_uv_auth_param: Option<&'a [u8; MAC_LEN]>,
}

fn encode(fields: &Fields<'_>) -> Request {
    let token = fields.pin_uv_auth_param.is_some();
    let mut enc = Encoder::command(CMD_MAKE_CREDENTIAL);
    enc.map(5 + usize::from(fields.rk) + 2 * usize::from(token));
    enc.int(KEY_CLIENT_DATA_HASH).bytes(fields.client_data_hash);
    enc.int(KEY_RP).map(2);
    enc.text("id").text(fields.rp.as_str());
    enc.text("name").text(RP_NAME);
    enc.int(KEY_USER).map(2);
    enc.text("id").bytes(fields.slot_id.as_bytes());
    enc.text("name").text(USER_NAME);
    enc.int(KEY_PUB_KEY_CRED_PARAMS).array(1).map(2);
    enc.text("alg").int(ALG_ES256);
    enc.text("type").text(PUBLIC_KEY);
    enc.int(KEY_EXTENSIONS).map(2);
    enc.text(EXT_CRED_PROTECT).uint(fields.cred_protect);
    enc.text(EXT_HMAC_SECRET).bool(true);
    if fields.rk {
        enc.int(KEY_OPTIONS).map(1).text("rk").bool(false);
    }
    if let Some(param) = fields.pin_uv_auth_param {
        enc.int(KEY_PIN_UV_AUTH_PARAM).bytes(param);
        enc.int(KEY_PIN_UV_AUTH_PROTOCOL).uint(PROTOCOL_TWO);
    }
    Request::new(enc.finish())
}
