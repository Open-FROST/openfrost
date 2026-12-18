//! NIP-01 events. Only a successful signature check or local signing can
//! construct an Event. Its authenticated fields stay read-only.
use crate::{nip44::MAX_CONTENT, Error, Random, Result};
use crate::{Encoded, Text};
use ofw_codec::hex;
use ofw_json::{parse_extract, Limits, Value};
mod render;
use ofw_secret::Secret;
use secp256k1::{schnorr::Signature, Keypair, Message, Secp256k1, XOnlyPublicKey};
use sha2::{Digest, Sha256};

pub type Id = [u8; 32];
pub type Tags = Vec<Vec<String>>;
const FIELDS: usize = 7;
const LIMITS: Limits = Limits {
    max_bytes: 128 * 1024,
    max_depth: 3,
    max_values: 1 << 15,
};

pub struct Identity {
    secret: Secret,
    public: XOnlyPublicKey,
}
crate::redact!(Identity);

impl Identity {
    pub fn from_bytes(key: &[u8; 32]) -> Result<Self> {
        Self::new(Secret::from_bytes(key))
    }

    pub fn generate(rng: &mut Random<'_>) -> Result<Self> {
        let mut bytes = Secret::zeroed(32);
        rng(bytes.as_mut_bytes()).map_err(|_| Error::Entropy)?;
        Self::new(bytes)
    }

    fn new(secret: Secret) -> Result<Self> {
        let mut pair = Keypair::from_seckey_slice(&Secp256k1::signing_only(), secret.as_bytes())
            .map_err(|_| Error::Key)?;
        let public = pair.x_only_public_key().0;
        pair.non_secure_erase();
        Ok(Self { secret, public })
    }

    pub fn public_key(&self) -> XOnlyPublicKey {
        self.public
    }

    pub fn conversation(&self, peer: XOnlyPublicKey) -> Result<crate::nip44::ConversationKey> {
        let key = self.secret.as_bytes().try_into().map_err(|_| Error::Key)?;
        crate::nip44::ConversationKey::ecdh(key, &peer.serialize())
    }

    pub fn sign(&self, draft: Draft, rng: &mut Random<'_>) -> Result<Event> {
        draft.check()?;
        let id = draft.id(self.public);
        let mut aux = Secret::zeroed(32);
        rng(aux.as_mut_bytes()).map_err(|_| Error::Entropy)?;
        let random = aux.as_bytes().try_into().map_err(|_| Error::Entropy)?;
        let ctx = Secp256k1::signing_only();
        let mut pair =
            Keypair::from_seckey_slice(&ctx, self.secret.as_bytes()).map_err(|_| Error::Key)?;
        let signature = ctx.sign_schnorr_with_aux_rand(&Message::from_digest(id), &pair, random);
        pair.non_secure_erase();
        let event = Event {
            id,
            author: self.public,
            draft,
            signature,
        };
        if event.json_len() > LIMITS.max_bytes {
            return Err(Error::Limit);
        }
        Ok(event)
    }
}

pub struct Draft {
    pub created_at: u64,
    pub kind: u16,
    pub tags: Tags,
    pub content: Text,
}
crate::redact!(Draft);

impl Drop for Draft {
    fn drop(&mut self) {
        for field in self.tags.drain(..).flatten() {
            ofw_secret::wipe(&mut field.into_bytes());
        }
    }
}

impl Draft {
    fn check(&self) -> Result<()> {
        let mut bytes = self.content.len();
        let mut values = FIELDS + 1;
        if bytes > MAX_CONTENT {
            return Err(Error::Limit);
        }
        for tag in &self.tags {
            values = values.saturating_add(tag.len()).saturating_add(1);
            if tag.is_empty() || values > LIMITS.max_values {
                return Err(Error::Event);
            }
            for field in tag {
                bytes = bytes.saturating_add(field.len());
                if bytes > LIMITS.max_bytes {
                    return Err(Error::Limit);
                }
            }
        }
        Ok(())
    }
}

pub struct Event {
    id: Id,
    author: XOnlyPublicKey,
    draft: Draft,
    signature: Signature,
}
crate::redact!(Event);

impl Event {
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn author(&self) -> XOnlyPublicKey {
        self.author
    }
    pub fn draft(&self) -> &Draft {
        &self.draft
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let (obj, content) = parse_content(bytes)?;
        if !matches!(&obj,Value::Object(fields) if fields.len()==FIELDS) {
            return Err(Error::Event);
        }
        let id = lower_hex(string(&obj, "id")?)?;
        let pk = lower_hex::<32>(string(&obj, "pubkey")?)?;
        let author = XOnlyPublicKey::from_slice(&pk).map_err(|_| Error::Key)?;
        let sig = lower_hex::<64>(string(&obj, "sig")?)?;
        let signature = Signature::from_slice(&sig).map_err(|_| Error::Event)?;
        let draft = read_draft(obj, content)?;
        draft.check()?;
        if id != draft.id(author) {
            return Err(Error::Event);
        }
        Secp256k1::verification_only()
            .verify_schnorr(&signature, &Message::from_digest(id), &author)
            .map_err(|_| Error::Event)?;
        Ok(Self {
            id,
            author,
            draft,
            signature,
        })
    }
}

fn parse_content(bytes: &[u8]) -> Result<(Value, Text)> {
    if bytes.len() > LIMITS.max_bytes {
        return Err(Error::Limit);
    }
    let mut text = Encoded(Secret::with_capacity(bytes.len()));
    let obj = parse_extract(bytes, LIMITS, "content", &mut |part| {
        // Decoding JSON escapes can only shorten the original input.
        text.0
            .push_bytes(part.as_bytes())
            .expect("capacity covers entire input");
    })
    .map_err(|_| Error::Event)?;
    string(&obj, "content")?;
    Ok((obj, Text::checked(text)?))
}

fn read_draft(obj: Value, content: Text) -> Result<Draft> {
    let created_at = integer(&obj, "created_at")?;
    let kind = integer(&obj, "kind")?
        .try_into()
        .map_err(|_| Error::Event)?;
    let Value::Object(fields) = obj else {
        return Err(Error::Event);
    };
    let (_, value) = fields
        .into_iter()
        .find(|(k, _)| k == "tags")
        .ok_or(Error::Event)?;
    Ok(Draft {
        created_at,
        kind,
        tags: tags(value)?,
        content,
    })
}

pub(crate) fn lower_hex<const N: usize>(s: &str) -> Result<[u8; N]> {
    if s.len() != 2 * N || s.bytes().any(|b| b.is_ascii_uppercase()) {
        return Err(Error::Event);
    }
    hex::decode(s)
        .map_err(|_| Error::Event)?
        .try_into()
        .map_err(|_| Error::Event)
}

fn string<'a>(obj: &'a Value, key: &str) -> Result<&'a str> {
    match obj.get(key) {
        Some(Value::String(s)) => Ok(s),
        _ => Err(Error::Event),
    }
}

fn integer(obj: &Value, key: &str) -> Result<u64> {
    match obj.get(key) {
        Some(Value::Number(n)) => n.as_u64().ok_or(Error::Event),
        _ => Err(Error::Event),
    }
}

fn tags(value: Value) -> Result<Tags> {
    let Value::Array(tags) = value else {
        return Err(Error::Event);
    };
    tags.into_iter()
        .map(|tag| {
            let Value::Array(items) = tag else {
                return Err(Error::Event);
            };
            items
                .into_iter()
                .map(|v| match v {
                    Value::String(s) => Ok(s),
                    _ => Err(Error::Event),
                })
                .collect()
        })
        .collect()
}
