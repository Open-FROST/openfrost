use super::*;

#[test]
fn live_opens_after_local_replay_and_before_history() {
    let c = channel();
    let mut replay = Replay::after_local(&c);
    assert!(!replay.start(START, 1));
    let live = replay.live("live").encode().unwrap();
    assert!(live.contains(r#""limit":0"#));
    replay.live_opened().unwrap();
    assert!(replay.start(START, 1));
    assert!(!replay.start(START, 1));
    let mut s = Script::new(&c);
    s.connect(0);
    s.end(0);
    s.read.tick(DEADLINE);
    replay.processed(&s.finish(), DEADLINE).unwrap();
    assert!(replay.complete());
    assert!(!replay.start(Duration::MAX, 1));
}

#[test]
fn incomplete_replay_retries_after_one_two_and_four_then_unblocks() {
    let c = channel();
    let mut replay = Replay::after_local(&c);
    replay.live_opened().unwrap();
    let mut round = 1;
    let mut now = START;
    for delay in [1, 2, 4] {
        assert!(!replay.complete());
        let batch = Read::new(&c, [], round, now).finish().unwrap();
        assert!(replay.start(now, round));
        replay.processed(&batch, now).unwrap();
        assert!(replay.processed(&batch, now).is_err());
        round += 1;
        now += Duration::from_secs(delay);
        assert!(!replay.start(now - Duration::from_nanos(1), round));
    }
    let batch = Read::new(&c, [], round, now).finish().unwrap();
    assert!(replay.start(now, round));
    replay.processed(&batch, now).unwrap();
    assert!(replay.complete());
    assert!(!batch.complete());
    assert!(!replay.start(Duration::MAX, 1));
}

#[test]
fn a_batch_with_the_same_key_but_a_different_scope_cannot_advance_replay() {
    use crate::channel::{ChannelSecret, Scope};
    let c = channel();
    let other = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Signing(None));
    assert_eq!(other.id(), c.id());
    let mut replay = Replay::after_local(&c);
    replay.live_opened().unwrap();
    assert!(replay.start(START, 1));
    let batch = Read::new(&other, [], 1, START).finish().unwrap();
    assert_eq!(replay.processed(&batch, DEADLINE), Err(Error::Unexpected));
}

#[test]
fn stale_batch_cannot_advance_another_replay_attempt() {
    let c = channel();
    let mut replay = Replay::after_local(&c);
    replay.live_opened().unwrap();
    let batch = Read::new(&c, [], 1, START).finish().unwrap();
    assert!(replay.start(START, 1));
    replay.processed(&batch, START).unwrap();
    assert!(!replay.start(DEADLINE, 1));
    assert!(replay.start(DEADLINE, 2));
    assert_eq!(replay.processed(&batch, DEADLINE), Err(Error::Unexpected));
}

#[test]
fn lost_batch_counts_as_one_incomplete_replay_round() {
    let c = channel();
    let mut replay = Replay::after_local(&c);
    replay.live_opened().unwrap();
    assert!(replay.start(START, 1));
    let late = Read::new(&c, [], 1, START).finish().unwrap();
    assert_eq!(replay.lost(2, START), Err(Error::Unexpected));
    replay.lost(1, START).unwrap();
    assert_eq!(replay.lost(1, START), Err(Error::Unexpected));
    assert!(!replay.start(START, 2));
    assert!(!replay.start(DEADLINE, 1));
    assert!(replay.start(START + Duration::from_secs(1), 2));
    assert_eq!(replay.processed(&late, DEADLINE), Err(Error::Unexpected));
    replay.lost(2, DEADLINE).unwrap();
    for round in 3..=4 {
        assert!(!replay.complete());
        assert!(replay.start(Duration::MAX, round));
        replay.lost(round, Duration::MAX).unwrap();
    }
    assert!(replay.complete());
}
