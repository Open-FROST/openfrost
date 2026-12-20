use super::*;
use crate::{
    channel::{ChannelSecret, Scope},
    event::Identity,
    history::{Decision, Lookup},
};

fn lobby() -> Channel {
    let host = Identity::from_bytes(&[1; 32]).unwrap();
    ChannelSecret::from_bytes(&[9; 16]).channel(Scope::Keygen(host.public_key()))
}

fn outer(c: &Channel, inner: &Event, time: u64) -> Event {
    c.seal(inner, time, &mut |b| {
        b.fill(2);
        Ok(())
    })
    .unwrap()
}

fn partial(c: &Channel, events: &[&Event]) -> Batch {
    let mut s = Script::new(c);
    s.connect(0);
    for e in events {
        s.event(0, e);
    }
    s.read.failed(0).unwrap();
    s.read.tick(DEADLINE);
    s.finish()
}

#[test]
fn first_verified_creation_wins_even_in_a_partial_batch() {
    let c = lobby();
    let mut lookup = Lookup::new(&c, None).unwrap();
    assert!(lookup.start(START, 1));
    let first = signed(40, 3, "old");
    let later = signed(40, 2, "new");
    let a = outer(&c, &first, 5);
    let b = outer(&c, &later, 6);
    let unrelated = outer(&c, &signed(1, 2, ""), 1);
    let wrong = outer(&c, &non_host(), 0);
    let batch = partial(&c, &[&b, &a, &unrelated, &wrong]);
    assert!(!batch.complete());
    lookup.finish(&batch, DEADLINE).unwrap();
    lookup.observe(b.json().as_bytes());
    assert_eq!(lookup.decision(), Decision::Use(first.id()));
    assert!(!lookup.start(Duration::MAX, 1));
}

#[test]
fn a_local_or_live_creation_stops_lookups_and_prevents_publication() {
    let c = lobby();
    let inner = signed(40, 1, "lobby");
    for live in [false, true] {
        let mut lookup = Lookup::new(&c, None).unwrap();
        if live {
            assert!(lookup.start(START, 1));
            lookup.finish(&partial(&c, &[]), START).unwrap();
        }
        lookup.observe(outer(&c, &inner, 1).json().as_bytes());
        assert_eq!(lookup.decision(), Decision::Use(inner.id()));
        assert!(!lookup.start(Duration::MAX, 1));
    }
}

#[test]
fn complete_absence_allows_immediate_publication_only_for_the_same_channel() {
    let c = lobby();
    let mut lookup = Lookup::new(&c, None).unwrap();
    let mut s = Script::new(&c);
    s.connect(0);
    s.end(0);
    s.read.tick(DEADLINE);
    assert!(lookup.start(START, 1));
    assert!(lookup.finish(&partial(&channel(), &[]), DEADLINE).is_err());
    lookup.finish(&s.finish(), DEADLINE).unwrap();
    assert_eq!(lookup.decision(), Decision::Publish);
    assert!(!lookup.start(Duration::MAX, 1));
}

#[test]
fn six_inconclusive_lookups_double_the_delay_from_completion_then_publish_once() {
    let c = lobby();
    let mut lookup = Lookup::new(&c, None).unwrap();
    let batch = partial(&c, &[]);
    let mut round = 1;
    let mut now = START;
    assert!(lookup.finish(&batch, now).is_err());
    for delay in [2, 4, 8, 16, 32] {
        let batch = Read::new(&c, [], round, now).finish().unwrap();
        assert!(lookup.start(now, round));
        assert!(!lookup.start(now, round));
        now += Duration::from_secs(3);
        lookup.finish(&batch, now).unwrap();
        round += 1;
        now += Duration::from_secs(delay);
        assert_eq!(lookup.decision(), Decision::Ready(now));
        assert!(!lookup.start(now - Duration::from_nanos(1), round));
    }
    let batch = Read::new(&c, [], round, now).finish().unwrap();
    assert!(lookup.start(now, round));
    lookup.finish(&batch, now).unwrap();
    assert_eq!(lookup.decision(), Decision::Publish);
    assert!(!lookup.start(Duration::MAX, 1));
    assert!(lookup.finish(&batch, now).is_err());
}

#[test]
fn protocol_channels_and_signing_without_creator_checks_cannot_search() {
    assert!(Lookup::new(&channel(), None).is_err());
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Signing(None));
    assert!(Lookup::new(&c, None).is_err());
}

#[test]
fn signing_lookup_requires_and_applies_exact_ownership() {
    use crate::{
        creation::{Owners, Wallet},
        message::ChannelInitData,
        vectors::raw,
        wire::Wire,
    };
    let data = ChannelInitData::decode(&raw("ChannelInitData")).unwrap().0;
    let access = data.access_structure_id().unwrap();
    let id = access.as_bytes().try_into().unwrap();
    let c = data.signing_secret().unwrap().channel(Scope::Signing(None));
    let partial = Wallet::new(id, data.purpose, Owners::Known(&data.participants));
    assert!(Lookup::new(&c, Some(&partial)).is_err());
    let exact = Wallet::new(id, data.purpose, Owners::Exact(&data.participants));
    let mut lookup = Lookup::new(&c, Some(&exact)).unwrap();
    let inner = signed(40, 1, &data.content().unwrap());
    lookup.observe(outer(&c, &inner, 2).json().as_bytes());
    assert_eq!(lookup.decision(), Decision::Use(inner.id()));
}

fn non_host() -> Event {
    let draft = crate::event::Draft {
        kind: 40,
        created_at: 1,
        tags: vec![],
        content: "bad".into(),
    };
    Identity::from_bytes(&[2; 32])
        .unwrap()
        .sign(draft, &mut |buf| {
            buf.fill(1);
            Ok(())
        })
        .unwrap()
}

#[test]
fn live_creation_during_read_keeps_first_choice_and_finishes_once() {
    let c = lobby();
    let mut lookup = Lookup::new(&c, None).unwrap();
    let live = signed(40, 3, "live");
    assert!(lookup.start(START, 1));
    lookup.observe(outer(&c, &live, 3).json().as_bytes());
    let batch = partial(&c, &[&outer(&c, &signed(40, 1, "older"), 1)]);
    assert!(lookup.finish(&partial(&channel(), &[]), DEADLINE).is_err());
    assert_eq!(lookup.finish(&batch, DEADLINE), Ok(()));
    assert_eq!(lookup.decision(), Decision::Use(live.id()));
    assert!(lookup.finish(&batch, DEADLINE).is_err());
}

#[test]
fn live_creation_before_publication_revokes_the_publish_decision() {
    let c = lobby();
    let mut lookup = Lookup::new(&c, None).unwrap();
    let mut s = Script::new(&c);
    s.connect(0);
    s.end(0);
    s.read.tick(DEADLINE);
    assert!(lookup.start(START, 1));
    lookup.finish(&s.finish(), DEADLINE).unwrap();
    assert_eq!(lookup.decision(), Decision::Publish);
    let peer = signed(40, 3, "peer");
    lookup.observe(outer(&c, &peer, 3).json().as_bytes());
    assert_eq!(lookup.decision(), Decision::Use(peer.id()));
}

#[test]
fn stale_batch_cannot_advance_another_creation_attempt() {
    let c = lobby();
    let mut lookup = Lookup::new(&c, None).unwrap();
    let batch = partial(&c, &[]);
    assert!(lookup.start(START, 1));
    lookup.finish(&batch, START).unwrap();
    assert!(!lookup.start(DEADLINE, 1));
    assert!(lookup.start(DEADLINE, 2));
    assert_eq!(lookup.finish(&batch, DEADLINE), Err(Error::Unexpected));
}
