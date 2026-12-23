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
