use super::*;
use crate::Worker;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[test]
fn a_retired_deadline_cannot_shorten_the_next_idle_poll() {
    let mut worker = Worker::spawn(|control, _| {
        let timers = Timers::new(&|| FRAME_LIMIT, &control);
        timers.pending_count(FRAME_LIMIT);
        let start = Instant::now();
        let (_, wake) = timers
            .read_window(IDLE_POLL, |_, _| panic!("unexpected CLOSE"))?
            .unwrap();
        assert_eq!(timers.session.borrow().next_deadline(), None);
        assert!(wake >= start + IDLE_POLL, "kept the elapsed wake");
        Ok(())
    })
    .unwrap();
    assert!(matches!(
        worker.recv_timeout(FRAME_LIMIT),
        Ok(Some(Update::Expired(_)))
    ));
    assert_eq!(worker.recv_timeout(FRAME_LIMIT).err(), Some(Error::Closed));
}

fn blocked_samples(left: Duration) -> usize {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let (ready, start) = mpsc::sync_channel(0);
    let worker = Worker::spawn(move |control, _| {
        let clock = || {
            count.fetch_add(1, Ordering::Relaxed);
            FRAME_LIMIT - left
        };
        let timers = Timers::new(&clock, &control);
        timers.pending_count(FRAME_LIMIT);
        for _ in 0..=QUEUE_SIZE {
            control.queue(Update::Unreachable)?;
        }
        assert!(control.holding());
        ready.send(()).unwrap();
        timers.finish_step(Ok(()), |_, _| panic!("unexpected CLOSE"))
    })
    .unwrap();
    start.recv_timeout(FRAME_LIMIT).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    worker.stop().unwrap();
    calls.load(Ordering::Relaxed)
}

#[test]
fn a_held_update_does_not_spin_before_a_coarse_tick() {
    const MAX_SAMPLES: usize = 1024;
    let samples = [1, 1_000, 10_000].map(|ns| blocked_samples(Duration::from_nanos(ns)));
    assert!(samples.iter().all(|&n| n < MAX_SAMPLES), "{samples:?}");
}

const GAP: Duration = Duration::from_micros(500);

fn two_counts(timers: &Timers<'_>) {
    use ofw_nostr::{
        channel::{ChannelSecret, Scope},
        relay::{Client, Filter},
    };
    timers.pending_count(FRAME_LIMIT);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    timers
        .session
        .borrow_mut()
        .send(Client::Count("next", Filter::new(&c)), FRAME_LIMIT + GAP)
        .unwrap();
}

#[test]
fn a_retired_count_cannot_pause_the_next_idle_poll() {
    let mut worker = Worker::spawn(|control, _| {
        let timers = Timers::new(&|| FRAME_LIMIT, &control);
        two_counts(&timers);
        let tick = timers.idle_tick().unwrap();
        timers.complete(None, |_, _| panic!("unexpected CLOSE"))?;
        assert_eq!(
            timers.session.borrow().next_deadline(),
            Some(FRAME_LIMIT + GAP)
        );
        assert!(!timers.stalled(tick), "paused for a retired count");
        assert!(timers.stalled(timers.idle_tick().unwrap()));
        Ok(())
    })
    .unwrap();
    assert!(matches!(worker.recv_timeout(FRAME_LIMIT),
        Ok(Some(Update::Expired(Timeout::Count(id)))) if id == "soon"));
    assert_eq!(worker.recv_timeout(FRAME_LIMIT).err(), Some(Error::Closed));
}

#[test]
fn a_retired_count_cannot_pause_the_next_wait_for_space() {
    let (sent, seen) = mpsc::sync_channel(0);
    let worker = Worker::spawn(move |control, _| {
        let time = std::cell::Cell::new(Duration::ZERO);
        let clock = || time.replace(FRAME_LIMIT);
        let timers = Timers::new(&clock, &control);
        two_counts(&timers);
        for _ in 0..=QUEUE_SIZE {
            control.queue(Update::Unreachable)?;
        }
        assert!(control.holding());
        let mut previous = None;
        let now = Instant::now();
        let mut wait =
            || timers.wait_for_space(&mut previous, || now, |_, _| panic!("unexpected CLOSE"));
        assert_eq!(wait()?, Duration::ZERO);
        let next = wait()?;
        assert_eq!(
            timers.session.borrow().next_deadline(),
            Some(FRAME_LIMIT + GAP)
        );
        sent.send(next).unwrap();
        Ok(())
    })
    .unwrap();
    let wait = seen.recv_timeout(FRAME_LIMIT).unwrap();
    worker.stop().unwrap();
    assert_eq!(wait, GAP, "paused for a retired count");
}
