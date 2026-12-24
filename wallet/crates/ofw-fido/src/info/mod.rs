//! `authenticatorGetInfo`: design 24's profile check, the key's token paths, and the requests
//! that come before a key agreement.

mod limits;
mod profile;
mod retries;
#[cfg(test)]
mod tests;

pub(crate) use limits::Limits;
pub(crate) use retries::uv_tries;
pub use retries::PinRetries;

use ofw_keyslot::{FidoUv, SecurityKeyParams, MIN_FIDO_CRED_ID_LEN};

use crate::cbor::{Encoder, Map};
use crate::cose::credential_key;
use crate::credential::UvSetting;
use crate::ctap::{self, Request, RpId, CMD_CLIENT_PIN, CMD_GET_INFO};
use crate::error::FidoError;
use crate::proto::PROTOCOL_TWO;

const KEY_AAGUID: i64 = 0x03;
const KEY_OPTIONS: i64 = 0x04;
const KEY_FORCE_PIN_CHANGE: i64 = 0x0C;

const PIN_KEY_PROTOCOL: i64 = 0x01;
const PIN_KEY_SUBCOMMAND: i64 = 0x02;
const SUB_GET_PIN_RETRIES: u64 = 0x01;
const SUB_GET_KEY_AGREEMENT: u64 = 0x02;
const SUB_GET_UV_RETRIES: u64 = 0x07;

/// Bytes of an AAGUID.
pub const AAGUID_LEN: usize = 16;

/// A path by which a key grants a token after verifying its user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UvPath {
    /// The FIDO PIN, through `getPinUvAuthTokenUsingPinWithPermissions`.
    Pin,
    /// The key's built-in UV, through `getPinUvAuthTokenUsingUvWithPermissions`.
    BuiltIn,
}

impl UvPath {
    /// Returns the UV state a factor records when its key verifies by this path.
    pub const fn uv(self) -> FidoUv {
        match self {
            UvPath::Pin => FidoUv::Pin,
            UvPath::BuiltIn => FidoUv::BuiltIn,
        }
    }
}

/// The `getInfo` options this crate reads. `None` marks an option the key omits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Options {
    rk: Option<bool>,
    client_pin: Option<bool>,
    uv: Option<bool>,
    pin_uv_auth_token: Option<bool>,
    no_mc_ga_permissions_with_client_pin: Option<bool>,
    always_uv: Option<bool>,
    make_cred_uv_not_rqd: Option<bool>,
}

/// A key's `getInfo` that passed design 24's profile: `FIDO_2_1`, PIN protocol 2, `hmac-secret`
/// and `credProtect`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    aaguid: [u8; AAGUID_LEN],
    pub(crate) limits: Limits,
    options: Options,
    force_pin_change: bool,
}

impl Info {
    /// Returns the `authenticatorGetInfo` request.
    pub fn request() -> Request {
        Request::new(vec![CMD_GET_INFO])
    }

    /// Parses a `getInfo` response and refuses any key outside design 24's profile.
    pub fn parse(response: &[u8]) -> Result<Self, FidoError> {
        let body = ctap::response_map(response)?;
        let map = ctap::top(&body);
        profile::check(map)?;
        let force_pin_change = match map.int(KEY_FORCE_PIN_CHANGE) {
            None => false,
            Some(value) => value
                .as_bool()
                .ok_or(FidoError::Malformed("forcePINChange"))?,
        };
        let aaguid = ctap::exact(ctap::field(map, KEY_AAGUID, "aaguid")?, "aaguid")?;
        let limits = Limits::parse(map)?;
        let options = match map.int(KEY_OPTIONS) {
            None => Options::default(),
            Some(value) => parse_options(ctap::map(value, "options")?)?,
        };
        Ok(Self {
            aaguid,
            limits,
            options,
            force_pin_change,
        })
    }

    /// Returns the AAGUID the key claims, a hint of its model.
    pub fn aaguid(&self) -> [u8; AAGUID_LEN] {
        self.aaguid
    }

    /// Returns the largest request the key accepts: its `maxMsgSize`, or 1,024 bytes.
    pub fn max_msg_size(&self) -> usize {
        self.limits.max_msg_size
    }

    /// Whether the key requires a PIN change before issuing a PIN token.
    pub fn force_pin_change(&self) -> bool {
        self.force_pin_change
    }

    /// Returns whether the PIN path can grant `mc` and `ga` tokens.
    pub fn pin_path_usable(&self) -> bool {
        self.permits_pin_tokens() && !self.force_pin_change
    }

    /// A PIN change only helps if the key would otherwise grant both permissions.
    pub(crate) fn pin_change_blocks_path(&self) -> bool {
        self.force_pin_change && self.permits_pin_tokens()
    }

    fn permits_pin_tokens(&self) -> bool {
        let o = self.options;
        o.pin_uv_auth_token == Some(true)
            && o.client_pin == Some(true)
            && o.no_mc_ga_permissions_with_client_pin != Some(true)
    }

    /// Returns whether the built-in UV path can grant tokens.
    pub fn builtin_path_usable(&self) -> bool {
        self.options.pin_uv_auth_token == Some(true) && self.options.uv == Some(true)
    }

    /// Returns whether the key verifies its user at every use, so only UV on fits.
    pub fn always_uv(&self) -> bool {
        self.options.always_uv == Some(true)
    }

    /// Returns whether a factor with UV on can use this key.
    pub fn offers_uv_on(&self) -> bool {
        self.pin_path_usable() || self.builtin_path_usable()
    }

    /// Returns whether an enrolled factor with UV off can unlock with this key. A new factor with
    /// UV off also needs [`Info::creation_path`] to succeed.
    pub fn offers_uv_off(&self) -> bool {
        !self.always_uv()
    }

    /// Selects the token path and checks whether even the shortest credential could unlock.
    /// Call this after `getInfo`, before requesting an enrollment token. The key chooses the
    /// actual credential id, so [`crate::Creation::finish`] checks its length again.
    pub fn check_enrollment(
        &self,
        setting: UvSetting,
        rp: RpId,
    ) -> Result<Option<UvPath>, FidoError> {
        let path = self.creation_path()?;
        match setting {
            UvSetting::On if path.is_none() => return Err(FidoError::NoUvPath),
            UvSetting::Off if self.always_uv() => return Err(FidoError::AlwaysUv),
            _ => {}
        }
        self.limits
            .check_assertion(rp, MIN_FIDO_CRED_ID_LEN, setting == UvSetting::On)?;
        Ok(path)
    }

    /// Returns the preferred token path or `None` for tokenless creation. To start enrollment,
    /// use [`Info::check_enrollment`] with the chosen UV setting and RP id.
    ///
    /// The PIN path comes first. Without a usable path, creation needs no verification set up at
    /// all, or `makeCredUvNotRqd`. `alwaysUv` rules out tokenless creation (CTAP 2.1 6.1.2).
    pub fn creation_path(&self) -> Result<Option<UvPath>, FidoError> {
        if self.pin_path_usable() {
            return Ok(Some(UvPath::Pin));
        }
        if self.builtin_path_usable() {
            return Ok(Some(UvPath::BuiltIn));
        }
        if self.pin_change_blocks_path() {
            return Err(FidoError::PinChangeRequired);
        }
        let o = self.options;
        let set_up = o.client_pin == Some(true) || o.uv == Some(true);
        if self.always_uv() || (set_up && o.make_cred_uv_not_rqd != Some(true)) {
            return Err(FidoError::CannotEnroll);
        }
        Ok(None)
    }

    /// Returns whether a `makeCredential` may carry the `rk` option. A key that leaves out the
    /// `rk` option ID answers `CTAP2_ERR_UNSUPPORTED_OPTION` to any `rk` (CTAP 2.1 6.1.2).
    pub(crate) fn lists_rk(&self) -> bool {
        self.options.rk.is_some()
    }

    /// Checks the entry and the size of its assertion for `rp` before unlock. The app runs this
    /// check on the `getInfo` answer, before any token request, and
    /// [`Exchange::assertion`](crate::Exchange::assertion) runs it again.
    ///
    /// The app asks for a PIN entry's PIN before it reaches the key, so that entry needs the PIN
    /// path. A built-in entry may fall back to the PIN after a UV lockout, so either path serves
    /// that entry. The check also reads the entry's credential id and key, so a bad entry fails
    /// before any token request and before the user touches the key.
    pub fn check_entry(&self, entry: &SecurityKeyParams, rp: RpId) -> Result<(), FidoError> {
        let usable = match entry.uv {
            FidoUv::Off if self.always_uv() => return Err(FidoError::AlwaysUv),
            FidoUv::Off => true,
            FidoUv::Pin => self.pin_path_usable(),
            FidoUv::BuiltIn => self.offers_uv_on(),
        };
        if !usable && self.pin_change_blocks_path() {
            return Err(FidoError::PinChangeRequired);
        }
        if !usable {
            return Err(FidoError::NoUvPath);
        }
        let len = entry.credential_id.len();
        self.limits.check_id(len)?;
        credential_key(&entry.credential_pk)?;
        self.limits
            .check_assertion(rp, len, entry.uv != FidoUv::Off)
    }

    /// Returns the `getPINRetries` request.
    pub fn pin_retries_request(&self) -> Result<Request, FidoError> {
        client_pin_request(SUB_GET_PIN_RETRIES).within(self.max_msg_size())
    }

    /// Returns the `getUVRetries` request.
    pub(crate) fn uv_retries_request(&self) -> Result<Request, FidoError> {
        client_pin_request(SUB_GET_UV_RETRIES).within(self.max_msg_size())
    }

    /// Returns the `getKeyAgreement` request that starts an exchange.
    pub fn key_agreement_request(&self) -> Result<Request, FidoError> {
        client_pin_request(SUB_GET_KEY_AGREEMENT).within(self.max_msg_size())
    }
}

/// Builds an `authenticatorClientPIN` request that carries only the protocol and a subcommand.
fn client_pin_request(subcommand: u64) -> Request {
    let mut enc = Encoder::command(CMD_CLIENT_PIN);
    enc.map(2);
    enc.int(PIN_KEY_PROTOCOL).uint(PROTOCOL_TWO);
    enc.int(PIN_KEY_SUBCOMMAND).uint(subcommand);
    Request::new(enc.finish())
}

fn parse_options(map: Map<'_, '_>) -> Result<Options, FidoError> {
    let mut options = Options::default();
    for (key, value) in map.entries() {
        let name = key.as_text().ok_or(FidoError::Malformed("options"))?;
        let slot = match name {
            "rk" => &mut options.rk,
            "clientPin" => &mut options.client_pin,
            "uv" => &mut options.uv,
            "pinUvAuthToken" => &mut options.pin_uv_auth_token,
            "noMcGaPermissionsWithClientPin" => &mut options.no_mc_ga_permissions_with_client_pin,
            "alwaysUv" => &mut options.always_uv,
            "makeCredUvNotRqd" => &mut options.make_cred_uv_not_rqd,
            _ => continue,
        };
        *slot = Some(value.as_bool().ok_or(FidoError::Malformed("options"))?);
    }
    Ok(options)
}
