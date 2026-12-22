//! Limits shared by enrollment and unlock.

use ofw_keyslot::{MAX_FIDO_CRED_ID_LEN, MIN_FIDO_CRED_ID_LEN};

use crate::cbor::Map;
use crate::ctap::{self, RpId, DEFAULT_MAX_MSG_SIZE};
use crate::error::FidoError;

const KEY_MAX_MSG_SIZE: i64 = 0x05;
const KEY_MAX_CREDENTIAL_ID_LENGTH: i64 = 0x08;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    pub(super) max_msg_size: usize,
    max_credential_id_length: Option<u64>,
}

impl Limits {
    pub(super) fn parse(map: Map<'_, '_>) -> Result<Self, FidoError> {
        let max_msg_size = match map.int(KEY_MAX_MSG_SIZE) {
            None => DEFAULT_MAX_MSG_SIZE,
            Some(value) => usize::try_from(ctap::uint(value, "maxMsgSize")?)
                .map_err(|_| FidoError::Malformed("maxMsgSize"))?,
        };
        let max_credential_id_length = map
            .int(KEY_MAX_CREDENTIAL_ID_LENGTH)
            .map(|value| ctap::uint(value, "maxCredentialIdLength"))
            .transpose()?;
        if max_credential_id_length == Some(0) {
            return Err(FidoError::Malformed("maxCredentialIdLength"));
        }
        Ok(Self {
            max_msg_size,
            max_credential_id_length,
        })
    }

    /// Check both limits before using the id length to size an assertion.
    pub(crate) fn check_id(&self, len: usize) -> Result<(), FidoError> {
        if !(MIN_FIDO_CRED_ID_LEN..=MAX_FIDO_CRED_ID_LEN).contains(&len)
            || self
                .max_credential_id_length
                .is_some_and(|max| len as u64 > max)
        {
            return Err(FidoError::BadCredentialId);
        }
        Ok(())
    }

    pub(crate) fn check_assertion(&self, rp: RpId, len: usize, uv: bool) -> Result<(), FidoError> {
        if crate::assertion::request_len(rp, len, uv) > self.max_msg_size {
            return Err(FidoError::RequestTooLarge);
        }
        Ok(())
    }
}
