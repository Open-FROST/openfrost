//! Section 2 derivation and section 4 transport. A channel retains its
//! binding for creation checks even when two flows share a key schedule.

use crate::{
    buffer::Temporary,
    event::{Draft, Event, Id, Identity},
    nip44::ConversationKey,
    Error, Random, Result,
};
use ofw_codec::{base64, hex};
use ofw_secret::Secret;
use secp256k1::XOnlyPublicKey;
use sha2::{Digest, Sha256};

mod invite;
mod link;
pub use link::{Binding, Flow, Link};

const SECRET_LEN: usize = 16;
const OUTER: u16 = 4;
const DAY: u64 = 86400;
const MAX_SEND: usize = 65408;

/// The 16 secret bytes needed to derive channel keys.
pub struct ChannelSecret(Secret);
crate::redact!(ChannelSecret);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The channel role and any host or creation binding.
pub enum Scope {
    /// Keygen lobby bound to its host.
    Keygen(XOnlyPublicKey),
    /// Recovery lobby bound to its leader.
    Recovery(XOnlyPublicKey),
    /// Signing channel with an optional pinned creation id.
    Signing(Option<Id>),
    /// Private subchannel for the selected keygen participants.
    Protocol,
}

impl Scope {
    fn lifetime(self) -> Option<u64> {
        match self {
            Self::Keygen(_) | Self::Protocol => Some(DAY),
            Self::Recovery(_) => Some(30 * DAY),
            Self::Signing(_) => None,
        }
    }
}

struct ChannelKeys {
    id: Id,
    shared: ConversationKey,
}
crate::redact!(ChannelKeys);

/// Keys and scope for a single coordination channel.
pub struct Channel {
    keys: ChannelKeys,
    scope: Scope,
}
crate::redact!(Channel);

fn prefix_hash(prefix: &'static [u8], secret: &[u8], host: &[u8]) -> [u8; 32] {
    Sha256::new()
        .chain_update([prefix.len() as u8])
        .chain_update(prefix)
        .chain_update(secret)
        .chain_update(host)
        .finalize()
        .into()
}

impl ChannelSecret {
    /// Draw a new channel secret with the supplied CSPRNG.
    pub fn generate(rng: &mut Random<'_>) -> Result<Self> {
        let mut secret = Secret::zeroed(SECRET_LEN);
        rng(secret.as_mut_bytes()).map_err(|_| Error::Entropy)?;
        Ok(Self(secret))
    }

    /// Copy the 16 bytes from a trusted invitation.
    pub fn from_bytes(secret: &[u8; SECRET_LEN]) -> Self {
        Self(Secret::from_bytes(secret))
    }

    /// Derive the signing channel secret for the given access structure.
    pub fn signing(access_structure_id: &[u8; 32]) -> Self {
        let hash = Temporary(prefix_hash(
            b"NOSTR_CHANNEL_SECRET/6",
            access_structure_id,
            &[],
        ));
        Self(Secret::from_bytes(&hash.0[..SECRET_LEN]))
    }

    /// Derive the relay id and encryption key for this scope.
    pub fn channel(&self, scope: Scope) -> Channel {
        let secret = self.0.as_bytes();
        let (id, shared) = match scope {
            Scope::Keygen(host) | Scope::Recovery(host) => (
                prefix_hash(b"NOSTR_LOBBY_CHANNEL_ID/1", secret, &host.serialize()),
                Temporary(prefix_hash(
                    b"NOSTR_LOBBY_SHARED_SECRET/1",
                    secret,
                    &host.serialize(),
                )),
            ),
            Scope::Signing(_) | Scope::Protocol => (
                prefix_hash(b"NOSTR_CHANNEL_ID", secret, &[]),
                Temporary(prefix_hash(b"NOSTR_CHANNEL_SHARED_SECRET", secret, &[])),
            ),
        };
        let keys = ChannelKeys {
            id,
            shared: ConversationKey::from_bytes(&shared.0),
        };
        Channel { keys, scope }
    }
}

impl Channel {
    /// Return the identifier carried by the outer h tag.
    pub fn id(&self) -> Id {
        self.keys.id
    }
    /// Return the channel role and binding.
    pub fn scope(&self) -> Scope {
        self.scope
    }

    /// Build the relay subscription filter for this channel.
    pub fn filter(&self) -> String {
        format!(
            r##"{{"kinds":[{OUTER}],"#h":["{}"]}}"##,
            hex::encode(&self.id())
        )
    }

    /// Use a new outer identity and nonce even when sending the same event again.
    pub fn seal(&self, inner: &Event, now: u64, rng: &mut Random<'_>) -> Result<Event> {
        let mut tags = vec![vec!["h".into(), hex::encode(&self.id())]];
        if let Some(ttl) = self.scope.lifetime() {
            let until = now.checked_add(ttl).ok_or(Error::Limit)?;
            tags.push(vec!["expiration".into(), until.to_string()]);
        }
        if inner.json_len() > MAX_SEND {
            return Err(Error::Limit);
        }
        let plain = inner.json();
        let encrypted = self.keys.shared.encrypt(plain.as_bytes(), rng)?;
        let content = base64::encode(&encrypted).into();
        let draft = Draft {
            kind: OUTER,
            created_at: now,
            tags,
            content,
        };
        Identity::generate(rng)?.sign(draft, rng)
    }

    /// Verify the outer JSON and return the authenticated inner event.
    pub fn open(&self, json: &[u8]) -> Result<Event> {
        self.decrypt(&Event::parse(json)?)
    }

    /// Check a verified envelope against this channel, decrypt it and verify the inner signature.
    pub fn decrypt(&self, outer: &Event) -> Result<Event> {
        self.check_envelope(outer)?;
        let plain = self.keys.shared.decrypt_text(&outer.draft().content)?;
        Event::parse(plain.as_bytes())
    }

    /// Return the first valid decimal expiration for this channel, if any.
    /// A relay can rewrap the same content with another expiration or none.
    pub fn expiration(&self, outer: &Event) -> Result<Option<u64>> {
        self.check_envelope(outer)?;
        Ok(outer.draft().tags.iter().find_map(|tag| {
            let [name, time, ..] = tag.as_slice() else {
                return None;
            };
            if name == "expiration" && time.bytes().all(|b| b.is_ascii_digit()) {
                time.parse().ok()
            } else {
                None
            }
        }))
    }

    pub(crate) fn check_envelope(&self, outer: &Event) -> Result<()> {
        let id = hex::encode(&self.id());
        let draft = outer.draft();
        let matched = draft
            .tags
            .iter()
            .any(|tag| matches!(tag.as_slice(), [name, value, ..] if name == "h" && *value == id));
        if !matched || draft.kind != OUTER {
            return Err(Error::Event);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "channel_tests.rs"]
mod tests;
