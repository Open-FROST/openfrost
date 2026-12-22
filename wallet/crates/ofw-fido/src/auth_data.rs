//! Authenticator data (WebAuthn 6.1): the RP id hash, flags, counter, attested credential data
//! and extensions. Its CBOR parts go through the strict decoder, each with its own depth bound.

use ofw_keyslot::{MAX_FIDO_CRED_ID_LEN, MIN_FIDO_CRED_ID_LEN};

use crate::cbor::{decode, decode_prefix, Value};
use crate::ctap::HASH_LEN;
use crate::error::FidoError;
use crate::info::AAGUID_LEN;

/// The user is present.
pub(crate) const FLAG_UP: u8 = 0x01;
/// The user is verified.
pub(crate) const FLAG_UV: u8 = 0x04;
/// The credential is eligible for backup.
const FLAG_BE: u8 = 0x08;
/// The credential has a backup.
const FLAG_BS: u8 = 0x10;
/// Attested credential data follows the counter.
pub(crate) const FLAG_AT: u8 = 0x40;
/// Extension data ends the authenticator data.
pub(crate) const FLAG_ED: u8 = 0x80;

const FLAGS_AT: usize = HASH_LEN;
const COUNTER_LEN: usize = 4;
const FIXED_LEN: usize = HASH_LEN + 1 + COUNTER_LEN;
const CRED_ID_LEN_LEN: usize = 2;

/// Parsed authenticator data. Every part borrows from the bytes the signature covers.
#[derive(Debug)]
pub(crate) struct AuthData<'a> {
    pub(crate) rp_id_hash: &'a [u8],
    pub(crate) flags: u8,
    pub(crate) attested: Option<Attested<'a>>,
    pub(crate) extensions: Option<Value<'a>>,
}

/// Attested credential data, present only when a credential is made.
#[derive(Debug)]
pub(crate) struct Attested<'a> {
    pub(crate) aaguid: [u8; AAGUID_LEN],
    pub(crate) credential_id: &'a [u8],
    pub(crate) credential_key: Value<'a>,
}

impl<'a> AuthData<'a> {
    /// Parses authenticator data. The AT and ED flags decide which parts follow, and nothing may
    /// follow the last part.
    pub(crate) fn parse(bytes: &'a [u8]) -> Result<Self, FidoError> {
        let malformed = FidoError::Malformed("authData");
        if bytes.len() < FIXED_LEN {
            return Err(malformed);
        }
        let flags = bytes[FLAGS_AT];
        let mut rest = &bytes[FIXED_LEN..];
        let attested = if flags & FLAG_AT != 0 {
            let (attested, used) = parse_attested(rest)?;
            rest = &rest[used..];
            Some(attested)
        } else {
            None
        };
        let extensions = if flags & FLAG_ED != 0 {
            let value = decode(rest)?;
            value.as_map().ok_or(FidoError::Malformed("extensions"))?;
            Some(value)
        } else if rest.is_empty() {
            None
        } else {
            return Err(malformed);
        };
        Ok(Self {
            rp_id_hash: &bytes[..HASH_LEN],
            flags,
            attested,
            extensions,
        })
    }

    pub(crate) fn has(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }

    /// Refuses a credential that may be backed up or synced, because then the key doesn't hold
    /// it alone. Enrollment and unlock both run this check.
    pub(crate) fn check_device_bound(&self) -> Result<(), FidoError> {
        if self.has(FLAG_BE) || self.has(FLAG_BS) {
            return Err(FidoError::BackupEligible);
        }
        Ok(())
    }
}

fn parse_attested(bytes: &[u8]) -> Result<(Attested<'_>, usize), FidoError> {
    let malformed = FidoError::Malformed("attestedCredentialData");
    let header = AAGUID_LEN + CRED_ID_LEN_LEN;
    if bytes.len() < header {
        return Err(malformed);
    }
    let aaguid: [u8; AAGUID_LEN] = bytes[..AAGUID_LEN].try_into().expect("16 bytes");
    let id_len = usize::from(u16::from_be_bytes([
        bytes[AAGUID_LEN],
        bytes[AAGUID_LEN + 1],
    ]));
    if !(MIN_FIDO_CRED_ID_LEN..=MAX_FIDO_CRED_ID_LEN).contains(&id_len) {
        return Err(FidoError::BadCredentialId);
    }
    let Some(credential_id) = bytes.get(header..header + id_len) else {
        return Err(malformed);
    };
    let (credential_key, key_len) = decode_prefix(&bytes[header + id_len..])?;
    let attested = Attested {
        aaguid,
        credential_id,
        credential_key,
    };
    Ok((attested, header + id_len + key_len))
}
