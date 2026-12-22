use super::*;
use crate::{transport::WriteTimer, Worker};
use ofw_nostr::{
    channel::{ChannelSecret, Scope},
    relay::{Client, Filter},
};
use std::{cell::Cell, io, sync::atomic::Ordering};

fn automatic_closes(control: &Control) {
    let time = Cell::new(Duration::ZERO);
    let clock = || time.get();
    let timers = Timers::new(&clock, control);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    for id in ["first", "second"] {
        timers
            .session
            .borrow_mut()
            .send(Client::Req(id, Filter::new(&c)), time.get())
            .unwrap();
    }
    let mut sent = 0;
    let start = Instant::now();
    let result = timers.drain(|_, end| {
        assert!(end >= start + FRAME_LIMIT && end <= Instant::now() + FRAME_LIMIT);
        sent += 1;
        time.set(FRAME_LIMIT / 2);
        assert_eq!((&timers).wait().unwrap(), FRAME_LIMIT / 2);
        time.set(FRAME_LIMIT);
        Ok(())
    });
    assert_eq!(result, Err(Error::TimedOut));
    assert_eq!(sent, 1);
}

#[test]
fn caller_clock_consumes_the_automatic_close_batch_budget() {
    let mut worker = Worker::spawn(|control, _| {
        automatic_closes(&control);
        Ok(())
    })
    .unwrap();
    for _ in 0..2 {
        assert!(matches!(
            worker.recv_timeout(FRAME_LIMIT),
            Ok(Some(Update::Expired(_)))
        ));
    }
    assert_eq!(worker.recv_timeout(FRAME_LIMIT).err(), Some(Error::Closed));
}

#[test]
fn caller_clock_consumes_shutdown_even_after_stop() {
    let mut worker = Worker::spawn(|control, _| {
        control.stop.store(true, Ordering::Release);
        let base = FRAME_LIMIT;
        let time = Cell::new(base);
        let clock = || time.get();
        let timers = Timers::new(&clock, &control);
        let start = Instant::now();
        timers.shutdown(|end| {
            assert!(end >= start + CLOSE_LIMIT && end <= Instant::now() + CLOSE_LIMIT);
            time.set(base + CLOSE_LIMIT / 2);
            assert_eq!((&timers).wait().unwrap(), CLOSE_LIMIT / 2);
            time.set(base + CLOSE_LIMIT);
            assert_eq!(
                (&timers).wait().unwrap_err().kind(),
                io::ErrorKind::TimedOut
            );
            Ok(())
        })
    })
    .unwrap();
    assert_eq!(worker.recv_timeout(FRAME_LIMIT).err(), Some(Error::Closed));
}
