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
        content: base64::encode(data).into(),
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

fn dispatch(data: &[u8]) {
    const KINDS: [u16; 8] = [0, 40, 42, 7800, 9001, 9002, 9003, 4];
    let Some((&selector, rest)) = data.split_first() else {
        return;
    };
    let key = Identity::generate(&mut fixture).unwrap();
    let host = key.public_key();
    let scopes = [
        Scope::Keygen(host),
        Scope::Protocol,
        Scope::Signing(None),
        Scope::Recovery(host),
    ];
    let scope = scopes[usize::from(selector >> 3) % scopes.len()];
    let c = ChannelSecret::from_bytes(&[3; 16]).channel(scope);
    let draft = make_draft(selector, KINDS[usize::from(selector) % KINDS.len()], rest);
    if let Ok(event) = key.sign(draft, &mut fixture) {
        let _ = c.read_inner(&event, None);
    }
}

fn make_draft(selector: u8, kind: u16, rest: &[u8]) -> Draft {
    let parts = rest.splitn(2, |b| *b == 0).collect::<Vec<_>>();
    let tags = parts[0]
        .split(|b| *b == b',')
        .filter(|t| !t.is_empty())
        .take(65)
        .map(|t| vec!["e".into(), String::from_utf8_lossy(t).into_owned()])
        .collect();
    let body = parts.get(1).copied().unwrap_or(rest);
    let content = if selector & 0x80 == 0 {
        base64::encode(body)
    } else {
        String::from_utf8_lossy(body).into_owned()
    };
    Draft {
        kind,
        tags,
        created_at: 1,
        content: content.into(),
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
        dispatch(data);
    }
});
