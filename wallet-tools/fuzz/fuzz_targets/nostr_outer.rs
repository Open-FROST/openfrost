//! Exercise untrusted JSON and ciphertext. Also make valid signatures
//! so mutations can reach the receiver beyond the signature check.
#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_codec::{base64, hex};
use ofw_nostr::{
    channel::{Channel, ChannelSecret, Scope},
    creation::{Owners, Wallet},
    event::{Draft, Event, Identity},
    inner::Body,
    message::{KeyPurpose, Network},
    nip44::{ConversationKey, MAX_CONTENT},
    Error,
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

// The seed must reach both trusted signing creation paths.
fn dispatch(data: &[u8]) -> bool {
    const CREATION: u16 = 40;
    const KINDS: [u16; 8] = [0, CREATION, 42, 7800, 9001, 9002, 9003, 4];
    let Some((&selector, rest)) = data.split_first() else {
        return false;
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
        let result = c.read_inner(&event, None);
        if event.draft().kind == CREATION && matches!(scope, Scope::Signing(_)) {
            assert_eq!(result.unwrap_err(), Error::Event);
            return signing_creation(&event);
        }
    }
    false
}

fn signing_creation(event: &Event) -> bool {
    // Keep the trusted id independent of mutations to the ChannelInitData vector.
    const ACCESS_ID: [u8; 32] = [
        0x9f, 0xf5, 0xbb, 0xc8, 0x35, 0x41, 0x6f, 0xf0, 0xeb, 0xff, 0x7d, 0xe7, 0xc7, 0x76, 0xdc,
        0xde, 0xc4, 0x65, 0x08, 0x6d, 0x62, 0xc7, 0x26, 0xa6, 0xac, 0x98, 0x63, 0xeb, 0x8c, 0x81,
        0x0a, 0x1b,
    ];
    let secret = ChannelSecret::signing(&ACCESS_ID);
    let pinned = secret.channel(Scope::Signing(Some(event.id())));
    let local = secret.channel(Scope::Signing(None));
    let wallet = Wallet::new(
        &ACCESS_ID,
        KeyPurpose::Bitcoin(Network::Bitcoin),
        Owners::Known(&[]),
    );
    let link = pinned.read_inner(event, None);
    let checked = local.read_inner(event, Some(&wallet));
    assert!(checked.is_err() || link.is_ok());
    [link, checked]
        .into_iter()
        .all(|read| read.is_ok_and(|inner| matches!(inner.body, Body::SigningCreation(_))))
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

fuzz_target!(
    init: assert!(
        dispatch(include_bytes!("../seeds/nostr_outer/signing-creation")),
        "both trusted reads must accept the signing creation seed"
    ),
    |data: &[u8]| {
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
    }
);
