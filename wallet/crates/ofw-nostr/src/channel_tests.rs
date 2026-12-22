use crate::{
    channel::*,
    event::{Draft, Event, Identity},
    fixtures::*,
    Error,
};
use ofw_codec::hex;
use ofw_json::Value;
use secp256k1::XOnlyPublicKey;

fn vectors() -> Value {
    json(include_bytes!(
        "../../../../doc/protocol/vectors/channels.json"
    ))
}

fn host(v: &Value) -> XOnlyPublicKey {
    XOnlyPublicKey::from_slice(&bytes::<32>(v, "host")).unwrap()
}

fn check(v: &Value, channel: Channel) {
    assert_eq!(hex::encode(&channel.id()), string(v, "channel_id"));
    assert_eq!(
        hex::encode(channel.keys.shared.0.as_bytes()),
        string(v, "shared_secret")
    );
    assert_eq!(format!("{:?}", channel.keys), "ChannelKeys(..)");
    assert_eq!(format!("{channel:#?}"), "Channel(..)");
}

#[test]
fn every_channel() {
    let v = vectors();
    let s = field(&v, "signing_channel");
    let secret = ChannelSecret::signing(&bytes(s, "access_structure_id"));
    assert_eq!(
        hex::encode(secret.0.as_bytes()),
        string(s, "channel_secret")
    );
    assert_eq!(format!("{secret:?}"), "ChannelSecret(..)");
    check(s, secret.channel(Scope::Signing(None)));
    for lobby in values(field(&v, "lobbies")) {
        let secret = ChannelSecret::from_bytes(&bytes(lobby, "channel_secret"));
        check(lobby, secret.channel(Scope::Keygen(host(lobby))));
        check(lobby, secret.channel(Scope::Recovery(host(lobby))));
        assert_ne!(
            secret.channel(Scope::Protocol).id(),
            bytes::<32>(lobby, "channel_id")
        );
    }
}

#[test]
fn link_vectors() {
    let v = vectors();
    for case in values(field(&v, "links")) {
        let url = string(case, "link");
        let link = Link::parse(url).unwrap();
        let expected = match url.split('/').nth(2).unwrap() {
            "channel" => Binding::Signing(bytes(case, "creation_event_id")),
            "keygen" => Binding::Keygen(host(case)),
            "recovery" => Binding::Recovery(host(case)),
            _ => unreachable!(),
        };
        assert_eq!(link.binding, expected);
        assert_eq!(
            link.secret.0.as_bytes(),
            &bytes::<16>(case, "channel_secret")
        );
        assert_eq!(
            link.encode().unwrap().as_bytes(),
            url.to_ascii_lowercase().as_bytes()
        );
        assert_eq!(format!("{link:#?}"), "Link(..)");
    }
}

#[test]
fn rejected_links() {
    let v = vectors();
    for case in values(field(&v, "rejected_links")) {
        let url = string(case, "link");
        let result = match case.get("parser").map(text) {
            Some("channel") => Link::parse_for(url, Flow::Signing),
            Some("keygen") => Link::parse_for(url, Flow::Keygen),
            None => Link::parse(url),
            _ => unreachable!(),
        };
        assert!(result.is_err(), "{}", string(case, "reason"));
    }
}

#[test]
fn misplaced_link_separator_fails_before_binding_decode() {
    let digits = "ab".repeat(SECRET_LEN + size_of::<Id>());
    for offset in [SECRET_LEN * 2 - 2, SECRET_LEN * 2 + 2] {
        let (first, last) = digits.split_at(offset);
        let body = format!("{first}/{last}");
        assert_eq!(link::segments(&body), Err(Error::Link));
        let url = format!("frostsnap://channel/{body}");
        assert_eq!(Link::parse(&url).unwrap_err(), Error::Link);
    }
}

fn fill(b: &mut [u8]) -> std::io::Result<()> {
    b.fill(9);
    Ok(())
}

fn inner(len: usize) -> Event {
    let draft = Draft {
        kind: 42,
        created_at: 1,
        tags: vec![],
        content: "y".repeat(len).into(),
    };
    Identity::generate(&mut fill)
        .unwrap()
        .sign(draft, &mut fill)
        .unwrap()
}

#[test]
fn wrap_and_open_all_channels() {
    let secret = ChannelSecret::generate(&mut fill).unwrap();
    let msg = inner(4);
    let host = msg.author();
    for (scope, ttl) in [
        (Scope::Protocol, 86400),
        (Scope::Keygen(host), 86400),
        (Scope::Recovery(host), 2592000),
        (Scope::Signing(None), 0),
    ] {
        let channel = secret.channel(scope);
        let outer = channel.seal(&msg, 12, &mut fill).unwrap();
        let draft = outer.draft();
        assert_eq!(draft.kind, 4);
        assert_eq!(draft.tags[0], ["h".into(), hex::encode(&channel.id())]);
        if ttl == 0 {
            assert_eq!(draft.tags.len(), 1);
        } else {
            assert_eq!(draft.tags[1], ["expiration".into(), (12 + ttl).to_string()]);
        }
        let opened = channel.open(outer.json().as_bytes()).unwrap();
        assert_eq!(opened.json(), msg.json());
        assert!(ChannelSecret::from_bytes(&[0; 16])
            .channel(scope)
            .open(outer.json().as_bytes())
            .is_err());
    }
}

#[test]
fn channel_limits_and_entropy() {
    let channel = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    let room = 65408 - inner(0).json().len();
    let msg = inner(room);
    let outer = channel.seal(&msg, 1, &mut fill).unwrap();
    assert_eq!(outer.draft().content.len(), 87472);
    assert!(channel.open(outer.json().as_bytes()).is_ok());
    assert!(matches!(
        channel.seal(&inner(room + 1), 0, &mut fill),
        Err(Error::Limit)
    ));
    assert!(channel.seal(&msg, u64::MAX, &mut fill).is_err());
    let mut fail = |_: &mut [u8]| Err(std::io::ErrorKind::Other.into());
    assert!(ChannelSecret::generate(&mut fail).is_err());
    assert!(channel.seal(&msg, 1, &mut fail).is_err());
}

#[test]
fn rewrapping_cannot_change_the_channel_or_forge_the_inner_event() {
    let channel = ChannelSecret::from_bytes(&[2; 16]).channel(Scope::Protocol);
    let identity = Identity::generate(&mut fill).unwrap();
    let outer = channel.seal(&inner(1), 0, &mut fill).unwrap();
    let tag = outer.draft().tags[0].clone();
    let content = outer.draft().content.as_str();
    let open = |kind, tags, content: &str| {
        let draft = Draft {
            kind,
            created_at: 1,
            tags,
            content: content.into(),
        };
        let copy = identity.sign(draft, &mut fill).unwrap();
        channel.open(copy.json().as_bytes())
    };
    assert!(open(4, vec![tag.clone()], content).is_ok());
    assert!(open(5, vec![tag.clone()], content).is_err());
    assert!(open(4, vec![], content).is_err());
    assert!(open(4, vec![tag.clone(), tag.clone()], content).is_ok());
    let forged = inner(1).json().replace("\"y\"", "\"z\"");
    let raw = channel
        .keys
        .shared
        .encrypt(forged.as_bytes(), &mut fill)
        .unwrap();
    assert!(open(4, vec![tag], &ofw_codec::base64::encode(&raw)).is_err());
}

#[test]
fn unrelated_tags_and_extra_elements_do_not_change_the_inner_event() {
    let c = ChannelSecret::from_bytes(&[2; 16]).channel(Scope::Protocol);
    let original = inner(1);
    let outer = c.seal(&original, 0, &mut fill).unwrap();
    let mut extended = outer.draft().tags[0].clone();
    extended.push("extra".into());
    let nonce = vec!["nonce".into(), "1".into(), "1".into()];
    let expiry = vec!["expiration".into(), "123".into(), "extra".into()];
    let draft = Draft {
        kind: 4,
        created_at: 1,
        tags: vec![nonce, extended, expiry],
        content: outer.draft().content.as_str().into(),
    };
    let copy = Identity::generate(&mut fill)
        .unwrap()
        .sign(draft, &mut fill)
        .unwrap();
    assert_eq!(c.expiration(&copy).unwrap(), Some(123));
    assert_eq!(c.decrypt(&copy).unwrap().id(), original.id());
}

fn expiration_tag(time: Option<&str>) -> Vec<String> {
    let mut tag = vec!["expiration".into()];
    tag.extend(time.map(String::from));
    tag
}

#[test]
fn expiration_is_advisory_and_uses_the_first_valid_decimal() {
    let channel = ChannelSecret::from_bytes(&[2; 16]).channel(Scope::Signing(None));
    let original = inner(1);
    let outer = channel.seal(&original, 0, &mut fill).unwrap();
    let signer = Identity::generate(&mut fill).unwrap();
    let overflow = "18446744073709551616";
    for (times, expected) in [
        (vec![None], None),
        (vec![Some("none")], None),
        (vec![Some("")], None),
        (vec![Some("12"), Some("13")], Some(12)),
        (vec![None, Some("none"), Some("012")], Some(12)),
        (vec![Some("+1"), Some(overflow), Some("0")], Some(0)),
    ] {
        let mut tags = outer.draft().tags.clone();
        tags.extend(times.into_iter().map(expiration_tag));
        let content = outer.draft().content.as_str().into();
        let draft = Draft {
            kind: OUTER,
            created_at: 1,
            tags,
            content,
        };
        let copy = signer.sign(draft, &mut fill).unwrap();
        assert_eq!(channel.decrypt(&copy).unwrap().id(), original.id());
        assert_eq!(channel.expiration(&copy), Ok(expected));
    }
}
