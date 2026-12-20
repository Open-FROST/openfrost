use crate::{
    channel::{Channel, ChannelSecret, Scope},
    event::{Event, Identity},
    history::{Lookup, Read, Replay},
    relay::Relay,
    relay_tests::signed,
    send::{Delivery, Effect, Gate, Publication},
    session::{Session, Timeout},
    Error,
};
use ofw_codec::hex;
use std::time::Duration;

const DUE: Duration = Duration::from_secs(5);

fn signing() -> Channel {
    ChannelSecret::from_bytes(&[3; 16]).channel(Scope::Signing(None))
}

fn seal(c: &Channel, inner: &Event) -> Event {
    c.seal(inner, 2, &mut |buf| {
        buf.fill(5);
        Ok(())
    })
    .unwrap()
}

fn ack(e: &Event, accepted: bool) -> String {
    let reason = if accepted { "" } else { "blocked: no" };
    format!(r#"["OK","{}",{accepted},"{reason}"]"#, hex::encode(&e.id()))
}

fn dispatch(p: &mut Publication<'_>, e: &Event) -> [Session; 2] {
    let mut sessions: [Session; 2] = Default::default();
    for (n, session) in sessions.iter_mut().enumerate() {
        let (r, msg) = p.next_request().unwrap();
        assert_eq!(r, n);
        let frame = session.send(msg, DUE).unwrap();
        assert_eq!(frame, format!(r#"["EVENT",{}]"#, e.json().as_str()));
        assert_eq!(p.delivery(r), Some(Delivery::Waiting));
    }
    assert!(p.next_request().is_none());
    sessions
}

#[test]
fn signing_sends_to_each_relay_once_and_applies_on_first_ok() {
    let c = signing();
    let e = seal(&c, &payload(9001, "SigningMessage::Request"));
    let mut p = Publication::new(&c, &e, [1, 0, 1], Gate::Open).unwrap();
    let mut sessions = dispatch(&mut p, &e);
    assert_eq!(p.take_effect(), None);
    for r in [1, 0] {
        let reply = sessions[r].receive(ack(&e, true).as_bytes()).unwrap();
        p.receive(r, &reply).unwrap();
        assert_eq!(p.delivery(r), Some(Delivery::Accepted));
        assert_eq!(p.take_effect(), (r == 1).then_some(Effect::Apply));
        assert_eq!(p.receive(r, &reply), Err(Error::Unexpected));
    }
    assert!(p.done());
    assert_eq!(p.take_effect(), None);
    assert!(p.next_request().is_none());
}

#[test]
fn pending_chat_and_shared_addresses_record_the_inner_id_only_after_acceptance() {
    for inner in [
        signed(42, 1, "hello"),
        payload(7800, "ReceiveAddressPayload"),
    ] {
        let c = signing();
        let e = seal(&c, &inner);
        let mut p = Publication::new(&c, &e, [0, 1], Gate::Open).unwrap();
        assert_eq!(p.take_effect(), Some(Effect::Pending(inner.id())));
        let mut sessions = dispatch(&mut p, &e);
        p.receive(0, &sessions[0].receive(ack(&e, false).as_bytes()).unwrap())
            .unwrap();
        assert_eq!(p.take_effect(), None);
        assert_eq!(p.delivery(0), Some(Delivery::Rejected));
        p.receive(1, &sessions[1].receive(ack(&e, true).as_bytes()).unwrap())
            .unwrap();
        assert_eq!(p.take_effect(), Some(Effect::Record(inner.id())));
        assert_eq!(p.take_effect(), None);
    }
}

#[test]
fn reject_and_timeout_purge_only_after_every_relay_finishes_without_an_ok() {
    let c = signing();
    let e = seal(&c, &payload(9001, "SigningMessage::Request"));
    let mut p = Publication::new(&c, &e, [0, 1], Gate::Open).unwrap();
    let mut sessions = dispatch(&mut p, &e);
    let no = sessions[0].receive(ack(&e, false).as_bytes()).unwrap();
    p.receive(0, &no).unwrap();
    assert_eq!(p.take_effect(), None);
    let Some(Timeout::Publish(id)) = sessions[1].tick(DUE).pop() else {
        panic!()
    };
    p.timeout(1, id).unwrap();
    assert_eq!(p.delivery(1), Some(Delivery::TimedOut));
    assert_eq!(p.take_effect(), Some(Effect::Purge(e.id())));
    assert!(p.done());
    assert!(p.next_request().is_none());
    assert_eq!(p.take_effect(), None);
}

#[test]
fn no_relays_or_all_connections_failed_purge_without_retrying() {
    let c = signing();
    let e = seal(&c, &payload(9001, "SigningMessage::Request"));
    for relays in [vec![], vec![1, 2]] {
        let mut p = Publication::new(&c, &e, relays, Gate::Open).unwrap();
        while let Some((r, _)) = p.next_request() {
            p.failed(r).unwrap();
            assert_eq!(p.delivery(r), Some(Delivery::Failed));
        }
        assert!(p.done());
        assert_eq!(p.take_effect(), Some(Effect::Purge(e.id())));
        assert_eq!(p.take_effect(), None);
    }
}

#[test]
fn early_foreign_and_wrong_relay_acks_never_trigger_local_effects() {
    let c = signing();
    let e = seal(&c, &payload(9001, "SigningMessage::Request"));
    let mut p = Publication::new(&c, &e, [0], Gate::Open).unwrap();
    let reply = Relay::parse(ack(&e, true).as_bytes()).unwrap();
    assert!(p.receive(0, &reply).is_err());
    p.next_request().unwrap();
    let wrong = Relay::parse(ack(&signed(4, 2, "x"), true).as_bytes()).unwrap();
    assert!(p.receive(0, &wrong).is_err());
    assert!(p.receive(1, &reply).is_err());
    assert!(p.timeout(0, [0; 32]).is_err());
    assert_eq!(p.take_effect(), None);
    assert_eq!(p.delivery(0), Some(Delivery::Waiting));
}

fn lobby() -> Channel {
    let key = Identity::from_bytes(&[1; 32]).unwrap();
    ChannelSecret::from_bytes(&[3; 16]).channel(Scope::Keygen(key.public_key()))
}

#[test]
fn lobby_waits_for_replay_and_one_acceptance_even_if_another_relay_fails() {
    let c = lobby();
    let e = seal(&c, &payload(9002, "KeygenLobbyMessage::Presence"));
    let mut replay = Replay::after_local(&c);
    assert!(Publication::new(&c, &e, [0], Gate::Open).is_err());
    assert!(Publication::new(&c, &e, [0], Gate::Lobby(&replay)).is_err());
    replay.live_opened().unwrap();
    let mut read = Read::new(&c, [0], 1, DUE);
    assert!(replay.start(DUE, 1));
    read.connected(0, DUE).unwrap();
    let end = Relay::parse(br#"["EOSE","history-1-1"]"#).unwrap();
    read.receive(0, end, |_| true).unwrap();
    replay.processed(&read.finish().unwrap(), DUE).unwrap();
    let mut p = Publication::new(&c, &e, [0, 1], Gate::Lobby(&replay)).unwrap();
    let mut sessions = dispatch(&mut p, &e);
    assert_eq!(p.take_effect(), None);
    let yes = sessions[0].receive(ack(&e, true).as_bytes()).unwrap();
    p.receive(0, &yes).unwrap();
    assert_eq!(p.take_effect(), Some(Effect::Apply));
    p.failed(1).unwrap();
    assert!(p.done());
    assert_eq!(p.take_effect(), None);
}

#[test]
fn creation_needs_a_publish_decision_for_its_channel() {
    let c = lobby();
    let e = seal(&c, &payload(40, "LobbyChannelMetadata (Test)"));
    let mut lookup = Lookup::new(&c, None).unwrap();
    assert!(Publication::new(&c, &e, [0], Gate::Open).is_err());
    assert!(Publication::new(&c, &e, [0], Gate::Creation(&mut lookup)).is_err());
    let mut read = Read::new(&c, [0], 1, DUE);
    read.connected(0, DUE).unwrap();
    read.receive(
        0,
        Relay::parse(br#"["EOSE","history-1-1"]"#).unwrap(),
        |_| true,
    )
    .unwrap();
    assert!(lookup.start(DUE, 1));
    lookup.finish(&read.finish().unwrap(), DUE).unwrap();
    assert!(Publication::new(&c, &e, [0], Gate::Creation(&mut lookup)).is_ok());
    assert!(Publication::new(&c, &e, [0], Gate::Creation(&mut lookup)).is_err());
    assert!(Publication::new(&signing(), &e, [0], Gate::Creation(&mut lookup)).is_err());
}

#[test]
fn one_channels_replay_cannot_release_another_lobbys_sends() {
    let c = lobby();
    let mut replay = Replay::after_local(&c);
    replay.live_opened().unwrap();
    let mut read = Read::new(&c, [0], 1, DUE);
    assert!(replay.start(DUE, 1));
    read.connected(0, DUE).unwrap();
    let end = Relay::parse(br#"["EOSE","history-1-1"]"#).unwrap();
    read.receive(0, end, |_| true).unwrap();
    replay.processed(&read.finish().unwrap(), DUE).unwrap();
    let other = ChannelSecret::from_bytes(&[7; 16]).channel(c.scope());
    let event = seal(&other, &payload(9002, "KeygenLobbyMessage::Presence"));
    assert!(Publication::new(&other, &event, [0], Gate::Lobby(&replay)).is_err());
}

#[test]
fn immediate_acceptance_still_requests_every_remaining_relay() {
    let c = signing();
    let event = seal(&c, &payload(9001, "SigningMessage::Request"));
    let mut p = Publication::new(&c, &event, [0, 1], Gate::Open).unwrap();
    let (first, _) = p.next_request().unwrap();
    let reply = Relay::parse(ack(&event, true).as_bytes()).unwrap();
    p.receive(first, &reply).unwrap();
    assert_eq!(p.take_effect(), Some(Effect::Apply));
    assert!(!p.done());
    assert_eq!(p.next_request().unwrap().0, 1);
    assert!(p.next_request().is_none());
}

mod validation;

fn payload(kind: u16, name: &str) -> Event {
    signed(
        kind,
        1,
        &ofw_codec::base64::encode(&crate::vectors::raw(name)),
    )
}

#[test]
fn queued_failure_settles_once_and_purges_after_the_last_failure() {
    let c = signing();
    let e = seal(&c, &payload(9001, "SigningMessage::Request"));
    let mut p = Publication::new(&c, &e, [0, 1], Gate::Open).unwrap();
    let reply = Relay::parse(ack(&e, true).as_bytes()).unwrap();
    assert_eq!(p.receive(0, &reply), Err(Error::Unexpected));
    assert_eq!(p.timeout(0, e.id()), Err(Error::Unexpected));
    assert_eq!(p.failed(2), Err(Error::Unexpected));
    assert_eq!(p.delivery(0), Some(Delivery::Queued));
    p.failed(0).unwrap();
    assert_eq!(p.delivery(0), Some(Delivery::Failed));
    assert_eq!(p.failed(0), Err(Error::Unexpected));
    assert!(!p.done());
    assert_eq!(p.take_effect(), None);
    p.failed(1).unwrap();
    assert!(p.done());
    assert!(p.next_request().is_none());
    assert_eq!(p.take_effect(), Some(Effect::Purge(e.id())));
    assert_eq!(p.take_effect(), None);
}

#[test]
fn queued_failure_skips_the_request_and_preserves_an_acceptance() {
    let c = signing();
    let e = seal(&c, &payload(9001, "SigningMessage::Request"));
    let mut p = Publication::new(&c, &e, [0, 1, 2], Gate::Open).unwrap();
    p.failed(0).unwrap();
    assert_eq!(p.next_request().unwrap().0, 1);
    let reply = Relay::parse(ack(&e, true).as_bytes()).unwrap();
    p.receive(1, &reply).unwrap();
    p.failed(2).unwrap();
    assert!(p.done());
    assert!(p.next_request().is_none());
    assert_eq!(p.take_effect(), Some(Effect::Apply));
    assert_eq!(p.take_effect(), None);
}

#[test]
fn successful_ok_with_plain_text_applies_the_publication() {
    let c = signing();
    let e = seal(&c, &payload(9001, "SigningMessage::Request"));
    let mut p = Publication::new(&c, &e, [0], Gate::Open).unwrap();
    let mut session = Session::default();
    let (r, request) = p.next_request().unwrap();
    session.send(request, DUE).unwrap();
    let id = hex::encode(&e.id());
    let bad = format!(r#"["OK","{id}",true,1]"#);
    assert!(session.receive(bad.as_bytes()).is_err());
    assert!(session.pending(&e.id()));
    let ok = format!(r#"["OK","{id}",true,"stored"]"#);
    let reply = session.receive(ok.as_bytes()).unwrap();
    assert!(matches!(&reply, Relay::Ok(_, true, why) if why.message == "stored"));
    assert!(!session.pending(&e.id()));
    p.receive(r, &reply).unwrap();
    assert_eq!(p.delivery(r), Some(Delivery::Accepted));
    assert!(p.done());
    assert_eq!(p.take_effect(), Some(Effect::Apply));
    assert_eq!(p.take_effect(), None);
}
