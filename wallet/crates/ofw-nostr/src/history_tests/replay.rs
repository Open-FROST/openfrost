use super::*;

#[test]
fn live_opens_after_local_replay_and_before_history() {
    let c = channel();
    let mut replay = Replay::after_local();
    assert!(!replay.start(START));
    let live = replay.live("live", &c).encode().unwrap();
    assert!(live.contains(r#""limit":0"#));
    replay.live_opened().unwrap();
    assert!(replay.start(START));
    assert!(!replay.start(START));
    let mut s = Script::new(&c);
    s.connect(0);
    s.end(0);
    s.read.tick(DEADLINE);
    replay.processed(&s.finish(), DEADLINE).unwrap();
    assert!(replay.complete());
    assert!(!replay.start(Duration::MAX));
}

#[test]
fn incomplete_replay_retries_after_one_two_and_four_then_unblocks() {
    let c = channel();
    let mut replay = Replay::after_local();
    replay.live_opened().unwrap();
    let batch = Read::new(&c, [], 1, START).finish().unwrap();
    let mut now = START;
    for delay in [1, 2, 4] {
        assert!(!replay.complete());
        assert!(replay.start(now));
        replay.processed(&batch, now).unwrap();
        assert!(replay.processed(&batch, now).is_err());
        now += Duration::from_secs(delay);
        assert!(!replay.start(now - Duration::from_nanos(1)));
    }
    assert!(replay.start(now));
    replay.processed(&batch, now).unwrap();
    assert!(replay.complete());
    assert!(!batch.complete());
    assert!(!replay.start(Duration::MAX));
}
