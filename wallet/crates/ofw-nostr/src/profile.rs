//! Kind-0 metadata. Only the verified author supplies an in-channel pubkey.
use crate::{event::lower_hex, Error, Result};
use ofw_codec::hex;
use ofw_json::{parse, Limits, Value};

const LIMITS: Limits = Limits {
    max_bytes: u16::MAX as usize,
    max_depth: 16,
    max_values: 1 << 14,
};

/// Compare origins for the same author with strict greater-than.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    /// Public metadata from a relay.
    Public,
    /// In-channel metadata ordered by the signed timestamp.
    Channel(u64),
}

#[derive(PartialEq, Eq, Default)]
/// NIP-01 fields stored for a participant. Absent and null fields are equivalent.
pub struct Profile {
    /// Profile owner. In a channel this always comes from the signature.
    pub pubkey: Option<[u8; 32]>,
    /// Short name.
    pub name: Option<String>,
    /// Preferred display name.
    pub display_name: Option<String>,
    /// Free-form description.
    pub about: Option<String>,
    /// Untrusted avatar URL.
    pub picture: Option<String>,
    /// Untrusted banner URL.
    pub banner: Option<String>,
    /// Claimed NIP-05 identifier, without verification.
    pub nip05: Option<String>,
    /// Untrusted website URL.
    pub website: Option<String>,
}
crate::redact!(Profile);

/// Encode a profile key as a quoted lowercase hex string.
pub fn public_key_json(key: &[u8; 32]) -> String {
    Value::String(hex::encode(key)).to_string()
}

/// Read exactly 32 bytes from the quoted lowercase hex key.
pub fn parse_public_key(input: &str) -> Result<[u8; 32]> {
    let value = parse(input.as_bytes(), LIMITS).map_err(|_| Error::Message)?;
    let Value::String(s) = value else {
        return Err(Error::Message);
    };
    lower_hex(&s)
}

impl Profile {
    /// Decode stored metadata, including the optional public key.
    pub fn parse(input: &str) -> Result<Self> {
        Self::read(input, None)
    }
    pub(crate) fn read(input: &str, author: Option<[u8; 32]>) -> Result<Self> {
        let obj = parse(input.as_bytes(), LIMITS).map_err(|_| Error::Message)?;
        if !matches!(obj, Value::Object(_)) {
            return Err(Error::Message);
        }
        let field = |name| match obj.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            _ => Err(Error::Message),
        };
        Ok(Self {
            pubkey: match author {
                Some(key) => Some(key),
                None => field("pubkey")?.as_deref().map(lower_hex).transpose()?,
            },
            name: field("name")?,
            display_name: field("display_name")?,
            about: field("about")?,
            picture: field("picture")?,
            banner: field("banner")?,
            nip05: field("nip05")?,
            website: field("website")?,
        })
    }

    /// Serialize present fields in Frostsnap profile order.
    pub fn json(&self) -> String {
        self.serialize(self.pubkey)
    }
    pub(crate) fn metadata(&self) -> String {
        self.serialize(None)
    }

    fn serialize(&self, key: Option<[u8; 32]>) -> String {
        let mut fields = Vec::new();
        if let Some(key) = key {
            fields.push(("pubkey".into(), Value::String(hex::encode(&key))));
        }
        for (name, value) in [
            ("name", &self.name),
            ("display_name", &self.display_name),
            ("about", &self.about),
            ("picture", &self.picture),
            ("banner", &self.banner),
            ("nip05", &self.nip05),
            ("website", &self.website),
        ] {
            if let Some(s) = value {
                fields.push((name.into(), Value::String(s.clone())));
            }
        }
        Value::Object(fields).to_string()
    }
}
