use super::*;

fn transport(c: &Channel, event: &Event) -> crate::Result<(Event, Inner)> {
    let envelope = c.seal(event, 42, &mut fill).unwrap();
    c.receive(envelope.json().as_bytes(), None)
}

#[test]
fn profiles_allow_missing_and_explicitly_empty_fields() {
    let json = r#"{"pubkey":null,"name":"alice","display_name":null,"about":null,"picture":null,"banner":null,"nip05":null,"website":null}"#;
    let p = Profile::parse(json).unwrap();
    assert_eq!(p.json(), r#"{"name":"alice"}"#);
    assert!(Profile::parse(r#"{"name":1}"#).is_err());
    for input in [json, r#"{"pubkey":"bogus","name":"alice"}"#] {
        let msg = read(Scope::Signing(None), 0, input, vec![]).unwrap();
        let Body::Profile(profile) = msg.body else {
            panic!()
        };
        assert_eq!(profile.pubkey, Some(identity(1).public_key().serialize()));
        assert_eq!(profile.name.as_deref(), Some("alice"));
    }
}

#[test]
fn only_unreadable_leader_metadata_cancels_recovery() {
    let c = channel(Scope::Recovery(identity(1).public_key()));
    let bad = signed(40, "!", vec![]);
    let (event, msg) = transport(&c, &bad).unwrap();
    assert_eq!(event.id(), bad.id());
    assert!(matches!(msg.body, Body::RecoveryCreation(None)));
    assert!(c
        .sign_inner(&msg, Author::Generated(&identity(1)), 1, &mut fill)
        .is_err());
    let other = channel(Scope::Recovery(identity(2).public_key()));
    for kind in [40, 0, 9003] {
        assert!(transport(&other, &signed(kind, "!", vec![])).is_err());
    }
}

#[test]
fn preserve_invalid_starts_for_equivocation_checks() {
    let c = channel(Scope::Keygen(identity(1).public_key()));
    let start = ofw_codec::base64::encode(&raw("KeygenLobbyMessage::StartKeygen"));
    let valid = signed(9002, &start, vec![tag(1)]);
    for tags in [
        vec![],
        vec![tag(1); 65],
        vec![vec!["e".into(), "bad".into()]],
    ] {
        let invalid = signed(9002, &start, tags);
        for order in [[&valid, &invalid], [&invalid, &valid]] {
            for sent in order {
                let (event, msg) = transport(&c, sent).unwrap();
                assert_eq!(event.id(), sent.id());
                assert_eq!(
                    matches!(msg.body, Body::InvalidStart),
                    sent.id() == invalid.id()
                );
                assert_eq!(event.author(), sent.author());
                assert_eq!(event.draft().created_at, 1);
                assert_eq!(
                    c.sign_inner(&msg, Author::Generated(&identity(1)), 1, &mut fill)
                        .is_ok(),
                    sent.id() == valid.id()
                );
            }
        }
    }
}

#[test]
fn unrelated_kinds_are_distinct_from_damaged_events() {
    let host = identity(1).public_key();
    for (scope, kinds) in [
        (Scope::Keygen(host), &[42, 7800, 9001, 9003][..]),
        (Scope::Recovery(host), &[42, 7800, 9001, 9002]),
        (Scope::Protocol, &[0, 40, 42, 9003]),
        (Scope::Signing(None), &[9002, 9003, 7777]),
    ] {
        for &kind in kinds {
            let result = read(scope, kind, "!", vec![]);
            assert_eq!(result.unwrap_err(), crate::Error::Ignored);
        }
    }
}

fn scope_for(name: &str, host: &Identity) -> Scope {
    match name {
        "LobbyChannelMetadata" | "KeygenLobbyMessage" => Scope::Keygen(host.public_key()),
        "KeygenProtocolMessage" => Scope::Protocol,
        "RecoveryChannelMetadata" | "RecoveryLobbyMessage" => Scope::Recovery(host.public_key()),
        _ => Scope::Signing(None),
    }
}

fn refs(name: &str) -> Vec<u8> {
    match name {
        "KeygenLobbyMessage::StartKeygen" => vec![4, 2],
        "KeygenLobbyMessage::AckKeygen"
        | "SigningMessage::Offer"
        | "SigningMessage::Partial"
        | "SigningMessage::Cancel" => vec![7],
        s if s.starts_with("KeygenProtocolMessage") => vec![7],
        _ => vec![],
    }
}

fn variant(body: &Body) -> &'static str {
    match body {
        Body::SigningCreation(_) => "ChannelInitData",
        Body::KeygenCreation(Some(_)) => "LobbyChannelMetadata",
        Body::RecoveryCreation(Some(_)) => "RecoveryChannelMetadata",
        Body::Signing(_) => "SigningMessage",
        Body::Keygen(_) => "KeygenLobbyMessage",
        Body::Protocol(_) => "KeygenProtocolMessage",
        Body::Recovery(_) => "RecoveryLobbyMessage",
        Body::Receive(_) => "ReceiveAddressPayload",
        _ => panic!("unexpected or unreadable body"),
    }
}

#[test]
fn dispatch_typed_vectors_by_kind_and_channel() {
    let host = identity(1);
    let mut seen = 0;
    for case in values(field(&cases(), "vectors")) {
        let Some(kind) = case.get("kind") else {
            continue;
        };
        let name = string(case, "type");
        let kind = count(kind) as u16;
        let content = string(case, "content");
        let tags: Tags = refs(string(case, "name")).into_iter().map(tag).collect();
        let event = signed(kind, content, tags.clone());
        let scope = scope_for(name, &host);
        let c = channel(scope);
        let msg = if name == "ChannelInitData" {
            signing_creation(&event)
        } else {
            c.read_inner(&event, None).unwrap()
        };
        assert_eq!(variant(&msg.body), name);
        assert_eq!(msg.references, expected_refs(string(case, "name")));
        let output = emit(&c, &host, &msg);
        assert_eq!(output.draft().kind, kind);
        assert_eq!(output.draft().content, content);
        assert_eq!(output.draft().tags, tags);
        seen += 1;
    }
    assert_eq!(seen, 24);
}

fn signing_creation(event: &Event) -> Inner {
    let data = ChannelInitData::from_content(&event.draft().content).unwrap();
    let c = data
        .signing_secret()
        .unwrap()
        .channel(Scope::Signing(Some(event.id())));
    c.read_inner(event, None).unwrap()
}

fn emit(c: &Channel, host: &Identity, msg: &Inner) -> Event {
    if let Body::SigningCreation(data) = &msg.body {
        let c = data.signing_secret().unwrap().channel(Scope::Signing(None));
        return c.sign_inner(msg, Author::Throwaway, 1, &mut fill).unwrap();
    }
    c.sign_inner(msg, Author::Generated(host), 1, &mut fill)
        .unwrap()
}

fn expected_refs(name: &str) -> Vec<Id> {
    refs(name).into_iter().map(|n| [n; 32]).collect()
}
