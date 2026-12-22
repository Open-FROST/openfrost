use super::{Channel, ChannelSecret, Scope, SECRET_LEN};
use crate::{event::Id, Error, Result};
use ofw_codec::hex;
use ofw_secret::Secret;
use secp256k1::XOnlyPublicKey;
use std::io::Write;

const KEYGEN: &str = "frostsnap://keygen/";
const SIGNING: &str = "frostsnap://channel/";
const RECOVERY: &str = "frostsnap://recovery/";
const SECRET_HEX: usize = SECRET_LEN * 2;
const BINDING_HEX: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The expected purpose of an invitation.
pub enum Flow {
    /// Join the keygen host.
    Keygen,
    /// Join the signing channel at its pinned creation.
    Signing,
    /// Join the recovery leader.
    Recovery,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Public field committed to by an invitation.
pub enum Binding {
    /// Join the keygen host.
    Keygen(XOnlyPublicKey),
    /// Join the signing channel at its pinned creation.
    Signing(Id),
    /// Join the recovery leader.
    Recovery(XOnlyPublicKey),
}

impl Binding {
    fn parts(self) -> (&'static str, [u8; 32]) {
        match self {
            Self::Keygen(pk) => (KEYGEN, pk.serialize()),
            Self::Signing(id) => (SIGNING, id),
            Self::Recovery(pk) => (RECOVERY, pk.serialize()),
        }
    }
}

/// An invitation containing the secret and the binding to check.
pub struct Link {
    /// The secret shared by channel members.
    pub secret: ChannelSecret,
    /// The host, leader or creation named by the sender.
    pub binding: Binding,
}
crate::redact!(Link);

impl Link {
    /// Derive keys while retaining the link binding.
    pub fn channel(&self) -> Channel {
        self.secret.channel(match self.binding {
            Binding::Keygen(host) => Scope::Keygen(host),
            Binding::Recovery(host) => Scope::Recovery(host),
            Binding::Signing(id) => Scope::Signing(Some(id)),
        })
    }

    /// Consume and wipe a link, including on invalid UTF-8 or a rejected binding.
    pub fn parse_secret(input: Secret) -> Result<Self> {
        Self::parse(std::str::from_utf8(input.as_bytes()).map_err(|_| Error::Link)?)
    }

    /// Borrow link text from storage the caller will wipe.
    pub fn parse(input: &str) -> Result<Self> {
        let flow = if input.starts_with(KEYGEN) {
            Flow::Keygen
        } else if input.starts_with(SIGNING) {
            Flow::Signing
        } else {
            Flow::Recovery
        };
        Self::parse_for(input, flow)
    }

    /// Check the requested flow and parse borrowed text. The caller owns its wipe.
    pub fn parse_for(input: &str, flow: Flow) -> Result<Self> {
        let prefix = match flow {
            Flow::Keygen => KEYGEN,
            Flow::Signing => SIGNING,
            Flow::Recovery => RECOVERY,
        };
        if input.len() != prefix.len() + SECRET_HEX + 1 + BINDING_HEX {
            return Err(Error::Link);
        }
        let body = input.strip_prefix(prefix).ok_or(Error::Link)?;
        let (first, last) = segments(body)?;
        let bytes = hex::decode(last).map_err(|_| Error::Link)?;
        let host = || XOnlyPublicKey::from_slice(&bytes).map_err(|_| Error::Link);
        let binding = match flow {
            Flow::Keygen => Binding::Keygen(host()?),
            Flow::Recovery => Binding::Recovery(host()?),
            Flow::Signing => Binding::Signing(bytes.try_into().map_err(|_| Error::Link)?),
        };
        Ok(Self {
            secret: read_secret(first)?,
            binding,
        })
    }

    /// Write directly into fixed storage so an ordinary String never owns the link.
    pub fn encode(&self) -> Result<Secret> {
        let (prefix, last) = self.binding.parts();
        let mut link = Secret::with_capacity(prefix.len() + SECRET_HEX + 1 + BINDING_HEX);
        link.push_bytes(prefix.as_bytes())
            .map_err(|_| Error::Limit)?;
        for byte in self.secret.0.as_bytes() {
            write!(link, "{byte:02x}").map_err(|_| Error::Limit)?;
        }
        write!(link, "/{}", hex::encode(&last)).map_err(|_| Error::Limit)?;
        Ok(link)
    }
}

pub(super) fn segments(body: &str) -> Result<(&str, &str)> {
    let (first, last) = body.split_once('/').ok_or(Error::Link)?;
    // A misplaced slash could send secret digits into the public hex buffer.
    if first.len() != SECRET_HEX || last.len() != BINDING_HEX {
        return Err(Error::Link);
    }
    Ok((first, last))
}

fn read_secret(first: &str) -> Result<ChannelSecret> {
    if !first.is_ascii() {
        return Err(Error::Link);
    }
    let mut secret = Secret::zeroed(SECRET_LEN);
    for (dest, pair) in secret
        .as_mut_bytes()
        .iter_mut()
        .zip(first.as_bytes().chunks_exact(2))
    {
        let s = std::str::from_utf8(pair).map_err(|_| Error::Link)?;
        if !pair.iter().all(u8::is_ascii_hexdigit) {
            return Err(Error::Link);
        }
        *dest = u8::from_str_radix(s, 16).map_err(|_| Error::Link)?;
    }
    Ok(ChannelSecret(secret))
}
