use super::{Channel, ChannelSecret, Scope, SECRET_LEN};
use crate::{event::Identity, message::SubchannelInvite, Error, Random, Result};
use secp256k1::{Parity, XOnlyPublicKey};

impl ChannelSecret {
    /// Encrypt a private keygen subchannel secret for one selected member.
    pub fn invite(
        &self,
        host: &Identity,
        recipient: XOnlyPublicKey,
        rng: &mut Random<'_>,
    ) -> Result<SubchannelInvite> {
        let key = host.conversation(recipient)?;
        Ok(SubchannelInvite {
            recipient: recipient.public_key(Parity::Even).serialize(),
            ciphertext: key.encrypt(self.0.as_bytes(), rng)?,
        })
    }
}

impl SubchannelInvite {
    /// Call only after the start has selected this coordinator. The host
    /// key must be the verified author of that start.
    pub fn open(&self, member: &Identity, host: XOnlyPublicKey) -> Result<Channel> {
        if self.recipient != member.public_key().public_key(Parity::Even).serialize() {
            return Err(Error::Key);
        }
        let secret = member.conversation(host)?.decrypt(&self.ciphertext)?;
        if secret.len() != SECRET_LEN {
            return Err(Error::Payload);
        }
        Ok(ChannelSecret(secret).channel(Scope::Protocol))
    }
}
