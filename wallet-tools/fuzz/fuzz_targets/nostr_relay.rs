//! Parse untrusted relay text and check the boundaries on accepted replies.
#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_json::Quoted;
use ofw_nostr::{
    channel::{ChannelSecret, Scope},
    event::{Draft, Identity},
    relay::{Client, Filter, Relay, MAX_FRAME},
};

fn parse_data(data: &[u8]) {
    let Ok(message) = Relay::parse(data) else {
        return;
    };
    assert!(data.len() <= MAX_FRAME);
    match message {
        Relay::Event(id, event) => {
            assert!(Client::Close(&id).encode().is_ok());
            assert!(Client::Event(&event).encode().unwrap().len() <= MAX_FRAME);
        }
        Relay::Eose(id, _) | Relay::Count(id, ..) | Relay::Closed(id, _) => {
            assert!(Client::Close(&id).encode().is_ok());
        }
        _ => {}
    }
}

fuzz_target!(
    init: assert!(exercise(b"sub\0framed content")),
    |data: &[u8]| {
        parse_data(data);
        assert!(exercise(data));
    }
);

fn fixture(b: &mut [u8]) -> std::io::Result<()> {
    b.fill(7);
    Ok(())
}

fn queries(id: &str, data: &[u8]) {
    let c = ChannelSecret::from_bytes(&[3; 16]).channel(Scope::Protocol);
    let mut f = Filter::new(&c);
    let mut fields = data
        .chunks_exact(size_of::<u64>())
        .map(|b| u64::from_le_bytes(b.try_into().unwrap()));
    f.since = fields.next();
    f.until = fields.next();
    f.limit = fields.next().map(|n| n as u32);
    let valid =
        Client::Close(id).encode().is_ok() && !matches!((f.since,f.until),(Some(a),Some(b)) if a>b);
    for msg in [Client::Req(id, f), Client::Count(id, f)] {
        let encoded = msg.encode();
        assert_eq!(encoded.is_ok(), valid);
        if let Ok(frame) = encoded {
            assert!(frame.len() <= MAX_FRAME);
            ofw_json::parse(frame.as_bytes(), ofw_json::Limits::default()).unwrap();
        }
    }
}

// Mutating a serialized event alone almost always fails signature verification.
fn exercise(data: &[u8]) -> bool {
    const MAX_ID_INPUT: usize = 256;
    const MAX_BODY: usize = 4096;
    let mut parts = data.splitn(2, |b| *b == 0);
    let raw = parts.next().unwrap_or_default();
    let id = String::from_utf8_lossy(&raw[..raw.len().min(MAX_ID_INPUT)]);
    let body = parts.next().unwrap_or(data);
    queries(&id, body);
    let id = if Client::Close(&id).encode().is_ok() {
        id.as_ref()
    } else {
        "s"
    };
    let draft = Draft {
        kind: 4,
        created_at: 1,
        tags: vec![],
        content: ofw_codec::base64::encode(&body[..body.len().min(MAX_BODY)]).into(),
    };
    let author = Identity::generate(&mut fixture).unwrap();
    let event = author.sign(draft, &mut fixture).unwrap();
    let frame = format!(r#"["EVENT",{},{}]"#, Quoted(id), event.json().as_str());
    let Relay::Event(got, verified) = Relay::parse(frame.as_bytes()).unwrap() else {
        panic!()
    };
    assert_eq!(got, id);
    assert!(Client::Event(&verified).encode().unwrap().len() <= MAX_FRAME);
    verified.id() == event.id()
}
