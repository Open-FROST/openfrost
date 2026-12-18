//! Exercise untrusted JSON and ciphertext. Also make valid signatures
//! so mutations can reach the receiver beyond the signature check.
#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_codec::{base64, hex};
use ofw_nostr::{
    channel::{Channel, ChannelSecret, Scope},
    event::{Draft, Identity},
    nip44::{ConversationKey, MAX_CONTENT},
};

fn fixture(dst: &mut [u8]) -> std::io::Result<()> {
    dst.fill(7);
    Ok(())
}

fn signed(channel: &Channel, data: &[u8]) {
    let signer = Identity::generate(&mut fixture).unwrap();
    let draft = Draft {
        kind: 4,
        created_at: 1,
        tags: vec![vec!["h".into(), hex::encode(&channel.id())]],
        content: base64::encode(data),
    };
    let Ok(event) = signer.sign(draft, &mut fixture) else {
        return;
    };
    let _ = channel.decrypt(&event);
    if let Ok(outer) = channel.seal(&event, 2, &mut fixture) {
        let inner = channel.open(outer.json().as_bytes()).unwrap();
        assert_eq!(inner.id(), event.id());
    }
}

fuzz_target!(|data: &[u8]| {
    let channel = ChannelSecret::from_bytes(&[3; 16]).channel(Scope::Signing(None));
    let _ = channel.receive(data, None);
    let key = ConversationKey::from_bytes(&[5; 32]);
    let _ = key.decrypt(data);
    if let Ok(content) = std::str::from_utf8(data) {
        let _ = key.decrypt_text(content);
    }
    if data.len() <= MAX_CONTENT {
        signed(&channel, data);
    }
});
