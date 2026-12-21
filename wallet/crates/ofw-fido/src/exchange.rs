//! One exchange: a key agreement, at most one token, and the one command they serve.
//!
//! An exchange ends at its success and at any error, because every step that can fail takes the
//! exchange by value. Its platform key pair is drawn for it alone and dropped once the shared
//! secret exists. A retry, such as after a wrong PIN, starts a new exchange with a new key pair.

use core::fmt;
use ofw_secret::Secret;

use crate::cbor::Encoder;
use crate::cose::{self, ALG_KEY_AGREEMENT, POINT_LEN};
use crate::ctap::{self, Permission, Request, RpId, CMD_CLIENT_PIN};
use crate::entropy::Entropy;
use crate::error::FidoError;
use crate::info::{Info, UvPath};
use crate::pin::FidoPin;
use crate::proto::{self, SharedSecret, KEY_LEN, MAC_LEN, PROTOCOL_TWO};

const KEY_PROTOCOL: i64 = 0x01;
const KEY_SUBCOMMAND: i64 = 0x02;
const KEY_KEY_AGREEMENT: i64 = 0x03;
const KEY_PIN_HASH_ENC: i64 = 0x06;
const KEY_PERMISSIONS: i64 = 0x09;
const KEY_RP_ID: i64 = 0x0a;

const SUB_TOKEN_BY_UV: u64 = 0x06;
const SUB_TOKEN_BY_PIN: u64 = 0x09;

const RESPONSE_KEY_AGREEMENT: i64 = 0x01;
const RESPONSE_TOKEN: i64 = 0x02;

/// What a token request asks for: the path that verifies the user, the one permission, and the
/// RP id that the key binds the token to.
#[derive(Clone, Copy)]
struct Grant {
    path: UvPath,
    permission: Permission,
    rp: RpId,
}

/// A `pinUvAuthToken`, with the grant it came from.
pub(crate) struct Token {
    key: Secret,
    grant: Grant,
}

impl Token {
    /// `authenticate(token, message)`, as a command's `pinUvAuthParam`.
    pub(crate) fn authenticate(self, message: &[u8]) -> [u8; MAC_LEN] {
        proto::authenticate(self.key.as_bytes(), message)
    }

    /// Returns the path that verified the user.
    pub(crate) fn path(&self) -> UvPath {
        self.grant.path
    }

    /// Returns whether the key granted this token for `permission` on `rp`.
    pub(crate) fn serves(&self, permission: Permission, rp: RpId) -> bool {
        self.grant.permission == permission && self.grant.rp == rp
    }

    #[cfg(test)]
    pub(crate) fn bytes(&self) -> &[u8] {
        self.key.as_bytes()
    }

    #[cfg(test)]
    pub(crate) fn record_on_drop(&mut self) -> ofw_secret::DropHook {
        self.key.record_on_drop()
    }
}

enum TokenState {
    None,
    Asked(Grant),
    Held(Token),
}

/// One key agreement with a security key, and the token it may carry.
pub struct Exchange {
    info: Info,
    platform: [u8; POINT_LEN],
    shared: SharedSecret,
    token: TokenState,
}

impl fmt::Debug for Exchange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Exchange(..)")
    }
}

impl Exchange {
    /// Checks the key's `getKeyAgreement` point, draws the platform's key pair, and derives the
    /// shared secret. The platform's private key is wiped before this returns.
    pub fn begin(info: &Info, response: &[u8], rng: &mut dyn Entropy) -> Result<Self, FidoError> {
        let body = ctap::response_map(response)?;
        let point = ctap::field(ctap::top(&body), RESPONSE_KEY_AGREEMENT, "keyAgreement")?;
        let peer = cose::parse_p256(point, ALG_KEY_AGREEMENT).ok_or(FidoError::BadKeyAgreement)?;
        let platform_key = proto::draw_platform_key(rng)?;
        let (shared, public) = SharedSecret::agree(&platform_key, &peer);
        drop(platform_key);
        let platform = cose::sec1(&public);
        Ok(Self {
            info: info.clone(),
            platform,
            shared,
            token: TokenState::None,
        })
    }

    /// Builds `getPinUvAuthTokenUsingPinWithPermissions`, with `pinHashEnc` made from `pin`, and
    /// returns the exchange that waits for the token. Any error ends the exchange.
    ///
    /// The PIN's hash is wiped once it is encrypted. The caller keeps the PIN until the token
    /// arrives, then drops the PIN. The caller checks the PIN with [`FidoPin::validate`] before
    /// [`Exchange::begin`], because a PIN refused here ends the exchange.
    pub fn pin_token_request(
        self,
        pin: &FidoPin,
        permission: Permission,
        rp: RpId,
        rng: &mut dyn Entropy,
    ) -> Result<(Self, Request), FidoError> {
        let grant = self.check_ask(UvPath::Pin, permission, rp)?;
        let hash = pin.left_hash()?;
        let pin_hash_enc = self.shared.encrypt(hash.as_bytes(), rng)?;
        drop(hash);
        let request = self.token_request(grant, Some(&pin_hash_enc));
        self.ask(request, grant)
    }

    /// Builds `getPinUvAuthTokenUsingUvWithPermissions`, for a key with built-in UV, and returns
    /// the exchange that waits for the token. Any error ends the exchange.
    pub fn uv_token_request(
        self,
        permission: Permission,
        rp: RpId,
    ) -> Result<(Self, Request), FidoError> {
        let grant = self.check_ask(UvPath::BuiltIn, permission, rp)?;
        let request = self.token_request(grant, None);
        self.ask(request, grant)
    }

    /// Decrypts the token from the key's answer. Any error ends the exchange.
    pub fn accept_token(mut self, response: &[u8]) -> Result<Self, FidoError> {
        let grant = match self.token {
            TokenState::Asked(grant) => grant,
            TokenState::None => return Err(FidoError::TokenMissing),
            TokenState::Held(_) => return Err(FidoError::ExchangeUsed),
        };
        let body = ctap::response_map(response)?;
        let encrypted = ctap::bytes(
            ctap::field(ctap::top(&body), RESPONSE_TOKEN, "pinUvAuthToken")?,
            "pinUvAuthToken",
        )?;
        // Protocol 2's token has 32 bytes, so decrypt refuses any length but the IV and 32.
        let mut key = Secret::zeroed(KEY_LEN);
        self.shared
            .decrypt(encrypted, key.as_mut_bytes(), "pinUvAuthToken")?;
        self.token = TokenState::Held(Token { key, grant });
        Ok(self)
    }

    fn check_ask(
        &self,
        path: UvPath,
        permission: Permission,
        rp: RpId,
    ) -> Result<Grant, FidoError> {
        if !matches!(self.token, TokenState::None) {
            return Err(FidoError::ExchangeUsed);
        }
        let usable = match path {
            UvPath::Pin if self.info.pin_change_blocks_path() => {
                return Err(FidoError::PinChangeRequired)
            }
            UvPath::Pin => self.info.pin_path_usable(),
            UvPath::BuiltIn => self.info.builtin_path_usable(),
        };
        if !usable {
            return Err(FidoError::NoUvPath);
        }
        Ok(Grant {
            path,
            permission,
            rp,
        })
    }

    fn ask(mut self, request: Request, grant: Grant) -> Result<(Self, Request), FidoError> {
        let request = request.within(self.info.max_msg_size())?;
        self.token = TokenState::Asked(grant);
        Ok((self, request))
    }

    fn token_request(&self, grant: Grant, pin_hash_enc: Option<&[u8]>) -> Request {
        let subcommand = match grant.path {
            UvPath::Pin => SUB_TOKEN_BY_PIN,
            UvPath::BuiltIn => SUB_TOKEN_BY_UV,
        };
        let mut enc = Encoder::command(CMD_CLIENT_PIN);
        enc.map(5 + usize::from(pin_hash_enc.is_some()));
        enc.int(KEY_PROTOCOL).uint(PROTOCOL_TWO);
        enc.int(KEY_SUBCOMMAND).uint(subcommand);
        enc.int(KEY_KEY_AGREEMENT);
        cose::encode(&mut enc, &self.platform, ALG_KEY_AGREEMENT);
        if let Some(pin_hash_enc) = pin_hash_enc {
            enc.int(KEY_PIN_HASH_ENC).bytes(pin_hash_enc);
        }
        enc.int(KEY_PERMISSIONS).uint(grant.permission.bits());
        enc.int(KEY_RP_ID).text(grant.rp.as_str());
        Request::new(enc.finish())
    }

    /// Splits the exchange into the parts a command needs: the key's facts, the platform's
    /// public point, the shared secret, and the token if one is held.
    pub(crate) fn into_parts(self) -> Result<Parts, FidoError> {
        let token = match self.token {
            TokenState::None => None,
            TokenState::Asked { .. } => return Err(FidoError::TokenMissing),
            TokenState::Held(token) => Some(token),
        };
        Ok(Parts {
            info: self.info,
            platform: self.platform,
            shared: self.shared,
            token,
        })
    }

    #[cfg(test)]
    pub(crate) fn shared(&self) -> &SharedSecret {
        &self.shared
    }

    #[cfg(test)]
    pub(crate) fn record_shared_on_drop(&mut self) -> ofw_secret::DropHook {
        self.shared.record_on_drop()
    }

    #[cfg(test)]
    pub(crate) fn token(&mut self) -> Option<&mut Token> {
        match &mut self.token {
            TokenState::Held(token) => Some(token),
            _ => None,
        }
    }
}

/// The parts of an exchange, which its last command takes.
pub(crate) struct Parts {
    pub(crate) info: Info,
    pub(crate) platform: [u8; POINT_LEN],
    pub(crate) shared: SharedSecret,
    pub(crate) token: Option<Token>,
}
