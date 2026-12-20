//! Verified event dispatch. Stateful decisions such as which start a
//! reference names and whether this id has already been seen belong to replay.
use crate::{
    channel::{Channel, Scope},
    creation::Wallet,
    event::{Draft, Event, Id, Identity},
    message::*,
    profile::Profile,
    wire::Wire,
    Error, Random, Result,
};

mod tags;

pub(crate) const PROFILE: u16 = 0;
pub(crate) const CREATION: u16 = 40;
pub(crate) const CHAT: u16 = 42;
pub(crate) const RECEIVE: u16 = 7800;
const SIGNING: u16 = 9001;
const KEYGEN: u16 = 9002;
const RECOVERY: u16 = 9003;

/// Identity policy for outgoing inner events.
pub enum Author<'a> {
    /// An existing identity which must not automatically publish a profile.
    Imported(&'a Identity),
    /// An identity generated for coordination.
    Generated(&'a Identity),
    /// A fresh identity used once for signing-channel creation.
    Throwaway,
}

/// A typed inner message and the event ids named by its e tags.
pub struct Inner {
    /// Payload interpreted in the receiving channel scope.
    pub body: Body,
    /// Ordered inner ids. An invalid start has no usable references.
    pub references: Vec<Id>,
}

/// One interpreted event. Receive-only outcomes cannot be signed.
pub enum Body {
    /// Metadata attributed to the verified author.
    Profile(Profile),
    /// Even with unreadable metadata a verified host establishes the lobby.
    KeygenCreation(Option<LobbyChannelMetadata>),
    /// Only a verified leader can produce this. None requires lobby cancellation.
    RecoveryCreation(Option<RecoveryChannelMetadata>),
    /// Count the verified event id before rejecting this start's references.
    InvalidStart,
    /// Wallet and participant information for a signing channel.
    SigningCreation(ChannelInitData),
    /// Signing-channel text with at most one reply reference.
    Chat(crate::Text),
    /// A shared receive address index and memo.
    Receive(ReceiveAddressPayload),
    /// A stage of a remote signing session.
    Signing(SigningMessage),
    /// A keygen lobby message.
    Keygen(KeygenLobbyMessage),
    /// A private distributed key generation message.
    Protocol(KeygenProtocolMessage),
    /// A recovery lobby message.
    Recovery(RecoveryLobbyMessage),
}
crate::redact!(Inner);
crate::redact!(Body);

impl Channel {
    /// Decrypt, verify and interpret one relay event. When opening a signing
    /// channel from a wallet, pass that wallet's purpose and owner expectations.
    /// Skip [`Error::Ignored`]. Count host [`Body::InvalidStart`] ids for
    /// equivocation before rejecting their references. Only unreadable
    /// [`Body::RecoveryCreation`] from the leader cancels recovery here.
    pub fn receive(&self, json: &[u8], wallet: Option<&Wallet<'_>>) -> Result<(Event, Inner)> {
        let event = self.open(json)?;
        let inner = self.read_inner(&event, wallet)?;
        Ok((event, inner))
    }

    /// Interpret a verified event. Ignore unrelated kinds and keep invalid starts for replay.
    pub fn read_inner(&self, event: &Event, wallet: Option<&Wallet<'_>>) -> Result<Inner> {
        let draft = event.draft();
        let s = draft.content.as_str();
        let body = match (draft.kind, self.scope()) {
            (CREATION | PROFILE, Scope::Protocol) => return Err(Error::Ignored),
            (CREATION, _) => self.creation(event, wallet)?,
            (PROFILE, _) => Body::Profile(Profile::read(s, Some(event.author().serialize()))?),
            (CHAT, Scope::Signing(_)) => Body::Chat(s.into()),
            (RECEIVE, Scope::Signing(_)) => Body::Receive(Wire::from_content(s)?),
            (SIGNING, Scope::Signing(_)) => Body::Signing(Wire::from_content(s)?),
            (KEYGEN, Scope::Keygen(_)) => Body::Keygen(Wire::from_content(s)?),
            (KEYGEN, Scope::Protocol) => Body::Protocol(Wire::from_content(s)?),
            (RECOVERY, Scope::Recovery(_)) => Body::Recovery(Wire::from_content(s)?),
            _ => return Err(Error::Ignored),
        };
        let references = match tags::read(&body, &draft.tags) {
            Ok(ids) => ids,
            Err(_) if matches!(body, Body::Keygen(KeygenLobbyMessage::StartKeygen { .. })) => {
                return Ok(Inner {
                    body: Body::InvalidStart,
                    references: vec![],
                });
            }
            Err(e) => return Err(e),
        };
        Ok(Inner { body, references })
    }

    fn creation(&self, event: &Event, wallet: Option<&Wallet<'_>>) -> Result<Body> {
        let content = event.draft().content.as_str();
        match self.scope() {
            Scope::Keygen(host) if event.author() == host => {
                Ok(Body::KeygenCreation(Wire::from_content(content).ok()))
            }
            Scope::Recovery(leader) if event.author() == leader => {
                Ok(Body::RecoveryCreation(Wire::from_content(content).ok()))
            }
            Scope::Signing(None) if wallet.is_none() => Err(Error::Event),
            Scope::Signing(pin) if pin.is_none_or(|id| event.id() == id) => {
                let init = ChannelInitData::from_content(content).map_err(|_| Error::Ignored)?;
                self.check_wallet(&init, wallet)
                    .map_err(|_| Error::Ignored)?;
                Ok(Body::SigningCreation(init))
            }
            _ => Err(Error::Ignored),
        }
    }

    /// Signing-channel creation always gets a fresh throwaway identity.
    pub fn sign_inner(
        &self,
        inner: &Inner,
        author: Author<'_>,
        now: u64,
        rng: &mut Random<'_>,
    ) -> Result<Event> {
        let draft = inner.draft(self.scope(), now)?;
        match (author, &inner.body) {
            (Author::Throwaway, Body::SigningCreation(data)) => {
                if data.signing_secret()?.channel(self.scope()).id() != self.id() {
                    return Err(Error::Key);
                }
                Identity::generate(rng)?.sign(draft, rng)
            }
            (Author::Imported(_), Body::Profile(_))
            | (Author::Throwaway, _)
            | (_, Body::SigningCreation(_)) => Err(Error::Event),
            (Author::Generated(key) | Author::Imported(key), _) => {
                if draft.kind == CREATION && !self.is_host(key) {
                    return Err(Error::Event);
                }
                key.sign(draft, rng)
            }
        }
    }

    fn is_host(&self, key: &Identity) -> bool {
        matches!(self.scope(),Scope::Keygen(host)|Scope::Recovery(host) if host==key.public_key())
    }
}

impl Inner {
    fn draft(&self, scope: Scope, created_at: u64) -> Result<Draft> {
        let (kind, content) = self.body.fields(scope)?;
        Ok(Draft {
            kind,
            content,
            tags: tags::write(self)?,
            created_at,
        })
    }
}

impl Body {
    fn fields(&self, scope: Scope) -> Result<(u16, crate::Text)> {
        match (self, scope) {
            (Self::Profile(_), Scope::Protocol) => Err(Error::Event),
            (Self::Profile(p), _) => Ok((PROFILE, p.metadata().into())),
            (Self::KeygenCreation(Some(v)), Scope::Keygen(_)) => Ok((CREATION, v.content()?)),
            (Self::RecoveryCreation(Some(v)), Scope::Recovery(_)) => Ok((CREATION, v.content()?)),
            (Self::SigningCreation(v), Scope::Signing(None)) => Ok((CREATION, v.content()?)),
            (Self::Chat(s), Scope::Signing(_)) => Ok((CHAT, s.as_str().into())),
            (Self::Receive(v), Scope::Signing(_)) => Ok((RECEIVE, v.content()?)),
            (Self::Signing(v), Scope::Signing(_)) => Ok((SIGNING, v.content()?)),
            (Self::Keygen(v), Scope::Keygen(_)) => Ok((KEYGEN, v.content()?)),
            (Self::Protocol(v), Scope::Protocol) => Ok((KEYGEN, v.content()?)),
            (Self::Recovery(v), Scope::Recovery(_)) => Ok((RECOVERY, v.content()?)),
            _ => Err(Error::Event),
        }
    }
}
