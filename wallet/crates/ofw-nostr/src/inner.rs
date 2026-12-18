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

const PROFILE: u16 = 0;
const CREATION: u16 = 40;
const CHAT: u16 = 42;
const RECEIVE: u16 = 7800;
const SIGNING: u16 = 9001;
const KEYGEN: u16 = 9002;
const RECOVERY: u16 = 9003;

pub enum Author<'a> {
    Imported(&'a Identity),
    Generated(&'a Identity),
    Throwaway,
}

pub struct Inner {
    pub body: Body,
    pub references: Vec<Id>,
}

pub enum Body {
    Profile(Profile),
    /// Even with unreadable metadata a verified host establishes the lobby.
    KeygenCreation(Option<LobbyChannelMetadata>),
    RecoveryCreation(Option<RecoveryChannelMetadata>),
    /// Count the verified event id before rejecting this start's references.
    InvalidStart,
    SigningCreation(ChannelInitData),
    Chat(crate::Text),
    Receive(ReceiveAddressPayload),
    Signing(SigningMessage),
    Keygen(KeygenLobbyMessage),
    Protocol(KeygenProtocolMessage),
    Recovery(RecoveryLobbyMessage),
}
crate::redact!(Inner);
crate::redact!(Body);

impl Channel {
    /// Decrypt, verify and interpret one relay event. When opening a signing
    /// channel from a wallet, pass that wallet's purpose and owner expectations.
    pub fn receive(&self, json: &[u8], wallet: Option<&Wallet<'_>>) -> Result<(Event, Inner)> {
        let event = self.open(json)?;
        let inner = self.read_inner(&event, wallet)?;
        Ok((event, inner))
    }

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
            Scope::Signing(pin) if pin.is_none_or(|id| event.id() == id) => {
                let init = ChannelInitData::from_content(content)?;
                self.check_wallet(&init, wallet)?;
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
