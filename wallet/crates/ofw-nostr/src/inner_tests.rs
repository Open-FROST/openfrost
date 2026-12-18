use crate::{
    channel::*,
    creation::*,
    event::*,
    fixtures::*,
    inner::*,
    message::*,
    profile::*,
    vectors::{cases, raw},
    wire::Wire,
};
use ofw_codec::hex;

fn identity(byte: u8) -> Identity {
    Identity::from_bytes(&[byte; 32]).unwrap()
}
fn fill(dst: &mut [u8]) -> std::io::Result<()> {
    dst.fill(8);
    Ok(())
}
fn channel(scope: Scope) -> Channel {
    ChannelSecret::from_bytes(&[9; 16]).channel(scope)
}
fn signed(kind: u16, content: &str, tags: Tags) -> Event {
    identity(1)
        .sign(
            Draft {
                kind,
                created_at: 1,
                tags,
                content: content.into(),
            },
            &mut fill,
        )
        .unwrap()
}
fn read(scope: Scope, kind: u16, content: &str, tags: Tags) -> crate::Result<Inner> {
    channel(scope).read_inner(&signed(kind, content, tags), None)
}
fn tag(byte: u8) -> Vec<String> {
    vec!["e".into(), hex::encode(&[byte; 32])]
}

#[test]
fn profile_vectors() {
    let data = json(include_bytes!(
        "../../../../doc/protocol/vectors/profiles.json"
    ));
    for case in values(field(&data, "vectors")) {
        let input = string(case, "json");
        if string(case, "type") == "PublicKey" {
            assert_eq!(parse_public_key(input).unwrap(), [17; 32]);
            assert_eq!(public_key_json(&[17; 32]), input);
        } else {
            let profile = Profile::parse(input).unwrap();
            assert_eq!(profile.name.as_deref(), Some("alice"));
            assert_eq!(profile.json(), input);
            assert_eq!(Profile::parse(&profile.json()).unwrap(), profile);
        }
    }
}

#[test]
fn profile_origin_and_author() {
    let scope = Scope::Signing(None);
    let profile = Profile {
        pubkey: Some([3; 32]),
        name: Some("alice".into()),
        ..Default::default()
    };
    let msg = Inner {
        body: Body::Profile(profile),
        references: vec![],
    };
    let c = channel(scope);
    let key = identity(1);
    assert!(c
        .sign_inner(&msg, Author::Imported(&key), 1, &mut fill)
        .is_err());
    let event = c
        .sign_inner(&msg, Author::Generated(&key), 1, &mut fill)
        .unwrap();
    assert_eq!(event.draft().content, r#"{"name":"alice"}"#);
    let Body::Profile(profile) = c.read_inner(&event, None).unwrap().body else {
        panic!()
    };
    assert_eq!(profile.pubkey, Some(key.public_key().serialize()));
    assert!(read(scope, 0, &profile.json(), vec![]).is_ok());
    assert!(read(Scope::Protocol, 0, "{}", vec![]).is_err());
    assert!(Origin::Channel(0) > Origin::Public);
    assert!(Origin::Channel(10) > Origin::Channel(9));
}

#[test]
fn chat_and_reply_tags() {
    let c = channel(Scope::Signing(None));
    let mut msg = Inner {
        body: Body::Chat("hi".into()),
        references: vec![[4; 32]],
    };
    let key = identity(1);
    let event = c
        .sign_inner(&msg, Author::Imported(&key), 2, &mut fill)
        .unwrap();
    assert_eq!(event.draft().tags, [tag(4)]);
    assert_eq!(
        c.read_inner(&event, None).unwrap().references,
        msg.references
    );
    msg.references.push([5; 32]);
    assert!(c
        .sign_inner(&msg, Author::Imported(&key), 2, &mut fill)
        .is_err());
}

#[test]
fn only_the_first_reply_tag_counts() {
    let key = identity(1);
    let c = channel(Scope::Signing(None));
    for bad in [vec!["e".into()], vec!["e".into(), "invalid".into()]] {
        let tags = vec![bad, tag(4)];
        assert!(read(c.scope(), 42, "hello", tags)
            .unwrap()
            .references
            .is_empty());
    }
    assert!(read(Scope::Keygen(key.public_key()), 42, "", vec![]).is_err());
    assert!(read(c.scope(), 9001, "Aw==", vec![]).is_err());
    assert_eq!(
        read(c.scope(), 9001, "Aw==", vec![tag(1), tag(2)])
            .unwrap()
            .references,
        [[1; 32]]
    );
}

#[test]
fn uppercase_first_reply_does_not_fall_back_to_a_lowercase_id() {
    let mut first = tag(0xab);
    first[1].make_ascii_uppercase();
    let msg = read(Scope::Signing(None), 42, "hello", vec![first, tag(0xcd)]).unwrap();
    assert!(matches!(msg.body, Body::Chat(_)));
    assert!(msg.references.is_empty());
}

#[test]
fn every_start_reference_must_be_valid() {
    let scope = Scope::Keygen(identity(1).public_key());
    let start = ofw_codec::base64::encode(&raw("KeygenLobbyMessage::StartKeygen"));
    for tags in [vec![], vec![tag(1); 65], vec![tag(1), vec!["e".into()]]] {
        assert!(read(scope, 9002, &start, tags).is_ok());
    }
    let parsed = read(scope, 9002, &start, vec![tag(1); 64]).unwrap();
    assert_eq!(parsed.references.len(), 64);
    assert!(read(scope, 9002, "BQ==", vec![vec!["e".into()], tag(1)]).is_err());
}

#[test]
fn host_or_leader_must_sign_lobby_creation() {
    let host = identity(1).public_key();
    let other = identity(2).public_key();
    let event = signed(40, "invalid", vec![]);
    let lobby = channel(Scope::Keygen(host));
    assert!(matches!(
        lobby.read_inner(&event, None).unwrap().body,
        Body::KeygenCreation(None)
    ));
    assert!(channel(Scope::Keygen(other))
        .read_inner(&event, None)
        .is_err());
    assert!(channel(Scope::Recovery(host))
        .read_inner(&event, None)
        .is_ok());
    let content = ofw_codec::base64::encode(&raw("RecoveryChannelMetadata (hint 2)"));
    assert!(read(Scope::Recovery(host), 40, &content, vec![]).is_ok());
    assert!(read(Scope::Recovery(other), 40, &content, vec![]).is_err());
}

#[test]
fn pin_and_wallet_checks_are_independent() {
    let data = ChannelInitData::decode(&raw("ChannelInitData")).unwrap().0;
    let access = data.access_structure_id().unwrap();
    let wallet = Wallet::new(
        access.as_bytes().try_into().unwrap(),
        data.purpose,
        Owners::Known(&[]),
    );
    let secret = data.signing_secret().unwrap();
    let c = secret.channel(Scope::Signing(None));
    let other = identity(1);
    let msg = Inner {
        body: Body::SigningCreation(data),
        references: vec![],
    };
    assert!(c
        .sign_inner(&msg, Author::Generated(&other), 1, &mut fill)
        .is_err());
    let event = c.sign_inner(&msg, Author::Throwaway, 1, &mut fill).unwrap();
    assert_ne!(event.author(), other.public_key());
    assert_eq!(c.read_inner(&event, None).unwrap_err(), crate::Error::Event);
    assert!(c.read_inner(&event, Some(&wallet)).is_ok());
    let pinned = secret.channel(Scope::Signing(Some(event.id())));
    assert!(pinned.read_inner(&event, None).is_ok());
    let bad = secret.channel(Scope::Signing(Some([2; 32])));
    assert_eq!(
        bad.read_inner(&event, Some(&wallet)).unwrap_err(),
        crate::Error::Ignored
    );
}

#[test]
fn signing_creation_failures_are_ignored_during_replay() {
    use crate::Error::{Event, Ignored};
    let data = ChannelInitData::decode(&raw("ChannelInitData")).unwrap().0;
    let good = signed(40, &data.content().unwrap(), vec![]);
    let bad = signed(40, "!", vec![]);
    let secret = data.signing_secret().unwrap();
    let local = secret.channel(Scope::Signing(None));
    let wrong_wallet = Wallet::new(&[0; 32], data.purpose, Owners::Known(&[]));
    let wrong_key = channel(Scope::Signing(Some(good.id())));
    let pinned = secret.channel(Scope::Signing(Some(bad.id())));
    let errors = [
        pinned.read_inner(&bad, None).unwrap_err(),
        wrong_key.read_inner(&good, None).unwrap_err(),
        local.read_inner(&good, Some(&wrong_wallet)).unwrap_err(),
        local.read_inner(&bad, None).unwrap_err(),
    ];
    assert_eq!(errors, [Ignored, Ignored, Ignored, Event]);
}

#[path = "dispatch_tests.rs"]
mod dispatch;
