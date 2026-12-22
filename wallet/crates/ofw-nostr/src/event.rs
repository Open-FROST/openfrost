//! NIP-01 events. Only a successful signature check or local signing can
//! construct an Event. Its authenticated fields stay read-only.
use crate::{buffer::TemporaryPair, Encoded, Text};
use crate::{nip44::MAX_CONTENT, Error, Random, Result};
use ofw_codec::hex;
use ofw_json::{parse_extract, Limits, Value};
mod render;
use ofw_secret::Secret;
use secp256k1::{schnorr::Signature, Keypair, Message, Secp256k1, XOnlyPublicKey};
use sha2::{Digest, Sha256};

/// SHA-256 of the canonical NIP-01 array.
pub type Id = [u8; 32];
/// Ordered NIP-01 tags, each starting with its name.
pub type Tags = Vec<Vec<String>>;
const FIELDS: usize = 7;
pub(crate) const LIMITS: Limits = Limits {
    max_bytes: 128 * 1024,
    max_depth: 3,
    max_values: 1 << 15,
};

/// A Nostr signing key and its x-only public key.
pub struct Identity {
    secret: Secret,
    public: XOnlyPublicKey,
}
crate::redact!(Identity);

impl Identity {
    /// Import a valid secp256k1 secret scalar.
    pub fn from_bytes(key: &[u8; 32]) -> Result<Self> {
        Self::new(Secret::from_bytes(key))
    }

    /// Generate an identity with the supplied fallible CSPRNG.
    pub fn generate(rng: &mut Random<'_>) -> Result<Self> {
        let mut bytes = Secret::zeroed(32);
        rng(bytes.as_mut_bytes()).map_err(|_| Error::Entropy)?;
        Self::new(bytes)
    }

    fn new(secret: Secret) -> Result<Self> {
        let mut pair = Keypair::from_seckey_slice(&Secp256k1::signing_only(), secret.as_bytes())
            .map_err(|_| Error::Key)?;
        let public = TemporaryPair(&mut pair).0.x_only_public_key().0;
        Ok(Self { secret, public })
    }

    /// Return the verified identity used in NIP-01 events.
    pub fn public_key(&self) -> XOnlyPublicKey {
        self.public
    }

    /// Derive the peer-specific key for encrypted invites.
    pub fn conversation(&self, peer: XOnlyPublicKey) -> Result<crate::nip44::ConversationKey> {
        let key = self.secret.as_bytes().try_into().map_err(|_| Error::Key)?;
        crate::nip44::ConversationKey::ecdh(key, &peer.serialize())
    }

    /// Check the draft and sign its canonical digest with fresh auxiliary randomness.
    pub fn sign(&self, draft: Draft, rng: &mut Random<'_>) -> Result<Event> {
        draft.check()?;
        let id = draft.id(self.public);
        let mut aux = Secret::zeroed(32);
        rng(aux.as_mut_bytes()).map_err(|_| Error::Entropy)?;
        let random = aux.as_bytes().try_into().map_err(|_| Error::Entropy)?;
        let ctx = Secp256k1::signing_only();
        let mut pair =
            Keypair::from_seckey_slice(&ctx, self.secret.as_bytes()).map_err(|_| Error::Key)?;
        let signature = {
            let key = TemporaryPair(&mut pair);
            ctx.sign_schnorr_with_aux_rand(&Message::from_digest(id), key.0, random)
        };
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

/// Unsigned event data. Signing checks event limits before publication.
pub struct Draft {
    /// Unix time in seconds.
    pub created_at: u64,
    /// NIP-01 event kind.
    pub kind: u16,
    /// Tags in the order covered by the signature.
    pub tags: Tags,
    /// UTF-8 message text or ciphertext kept in wiping storage.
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

/// A locally signed or verified NIP-01 event.
pub struct Event {
    id: Id,
    author: XOnlyPublicKey,
    draft: Draft,
    signature: Signature,
}
crate::redact!(Event);

impl Event {
    /// Return the authenticated event id.
    pub fn id(&self) -> Id {
        self.id
    }
    /// Return the x-only key that signed the event.
    pub fn author(&self) -> XOnlyPublicKey {
        self.author
    }
    /// Borrow the authenticated fields.
    pub fn draft(&self) -> &Draft {
        &self.draft
    }

    /// Parse a bounded JSON object and verify its id and BIP-340 signature.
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
