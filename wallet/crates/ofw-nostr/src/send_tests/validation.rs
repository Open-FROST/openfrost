use super::*;

fn empty(c: &Channel) -> crate::history::Batch {
    let mut read = Read::new(c, [0], 1, DUE);
    read.connected(0, DUE).unwrap();
    let eose = Relay::parse(br#"["EOSE","history-1-1"]"#).unwrap();
    read.receive(0, eose, |_| true).unwrap();
    read.finish().unwrap()
}

#[test]
fn publication_requires_readable_creation_in_both_lobbies() {
    let host = Identity::from_bytes(&[1; 32]).unwrap().public_key();
    for (scope, name) in [
        (Scope::Keygen(host), "LobbyChannelMetadata (Test)"),
        (Scope::Recovery(host), "RecoveryChannelMetadata (no hint)"),
    ] {
        let c = ChannelSecret::from_bytes(&[2; 16]).channel(scope);
        let mut lookup = Lookup::new(&c, None).unwrap();
        assert!(lookup.start(DUE, 1));
        lookup.finish(&empty(&c), DUE).unwrap();
        let invalid = seal(&c, &signed(40, 1, ""));
        assert!(Publication::new(&c, &invalid, [0], Gate::Creation(&mut lookup)).is_err());
        let valid = seal(&c, &payload(40, name));
        assert!(Publication::new(&c, &valid, [0], Gate::Creation(&mut lookup)).is_ok());
    }
}

#[test]
fn publication_rejects_malformed_or_out_of_scope_messages() {
    let c = signing();
    for kind in [9001, 7800, 9002] {
        let e = seal(&c, &signed(kind, 1, ""));
        assert!(Publication::new(&c, &e, [0], Gate::Open).is_err());
    }
}

#[test]
fn publication_rejects_receive_only_invalid_start() {
    let c = lobby();
    let mut replay = Replay::after_local(&c);
    replay.live_opened().unwrap();
    assert!(replay.start(DUE, 1));
    replay.processed(&empty(&c), DUE).unwrap();
    let start = payload(9002, "KeygenLobbyMessage::StartKeygen");
    assert!(matches!(
        c.read_inner(&start, None).unwrap().body,
        crate::inner::Body::InvalidStart
    ));
    let e = seal(&c, &start);
    assert!(Publication::new(&c, &e, [0], Gate::Lobby(&replay)).is_err());
}

fn generated_profile(c: &Channel) -> Event {
    use crate::inner::{Author, Body, Inner};
    let member = Identity::from_bytes(&[2; 32]).unwrap();
    let profile = Inner {
        body: Body::Profile(Default::default()),
        references: vec![],
    };
    let inner = c
        .sign_inner(&profile, Author::Generated(&member), 1, &mut |buf| {
            buf.fill(7);
            Ok(())
        })
        .unwrap();
    seal(c, &inner)
}

#[test]
fn lobby_profiles_need_matching_local_replay_while_messages_wait_for_relays() {
    let host = Identity::from_bytes(&[1; 32]).unwrap().public_key();
    let secret = ChannelSecret::from_bytes(&[3; 16]);
    let keygen = secret.channel(Scope::Keygen(host));
    let recovery = secret.channel(Scope::Recovery(host));
    let member = payload(9002, "KeygenLobbyMessage::Presence");
    let peer = payload(9003, "RecoveryLobbyMessage::Presence");
    for (c, other, presence) in [(&keygen, &recovery, member), (&recovery, &keygen, peer)] {
        let replay = Replay::after_local(c);
        let profile = generated_profile(c);
        let foreign = ChannelSecret::from_bytes(&[7; 16]).channel(c.scope());
        for wrong in [other, &foreign] {
            let wrong_replay = Replay::after_local(wrong);
            assert!(Publication::new(c, &profile, [0], Gate::Lobby(&wrong_replay)).is_err());
        }
        assert!(Publication::new(c, &profile, [0], Gate::Open).is_err());
        let message = seal(c, &presence);
        let bad = seal(c, &signed(0, 1, "invalid"));
        for e in [&message, &bad] {
            assert!(Publication::new(c, e, [0], Gate::Lobby(&replay)).is_err());
        }
        assert!(!replay.complete());
        assert!(Publication::new(c, &profile, [0], Gate::Lobby(&replay)).is_ok());
    }
}
