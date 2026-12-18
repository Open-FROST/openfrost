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
    Public,
    Channel(u64),
}

#[derive(PartialEq, Eq, Default)]
pub struct Profile {
    pub pubkey: Option<[u8; 32]>,
    pub name: Option<String>,
    pub display_name: Option<String>,
    pub about: Option<String>,
    pub picture: Option<String>,
    pub banner: Option<String>,
    pub nip05: Option<String>,
    pub website: Option<String>,
}
crate::redact!(Profile);

pub fn public_key_json(key: &[u8; 32]) -> String {
    Value::String(hex::encode(key)).to_string()
}

pub fn parse_public_key(input: &str) -> Result<[u8; 32]> {
    let value = parse(input.as_bytes(), LIMITS).map_err(|_| Error::Message)?;
    let Value::String(s) = value else {
        return Err(Error::Message);
    };
    lower_hex(&s)
}

impl Profile {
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
