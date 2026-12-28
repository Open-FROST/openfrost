use super::*;
use crate::{transport::attempt, Worker};
use ofw_nostr::{
    channel::{ChannelSecret, Scope},
    relay::{Client, Filter},
};
use std::{cell::Cell, io};

const SOON: Duration = Duration::from_millis(10);

fn pending(timers: &Timers<'_>) {
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    let f = Filter::new(&c);
    let mut s = timers.session.borrow_mut();
    s.send(Client::Count("first", f), SOON).unwrap();
    s.send(Client::Req("page", f), SOON).unwrap();
    s.send(Client::Count("last", f), FRAME_LIMIT).unwrap();
}

fn script(timers: &Timers<'_>, time: &Cell<Duration>, fail: bool) {
    pending(timers);
    let end = Instant::now() + FRAME_LIMIT;
    let result = attempt(end, None, false, &timers, |wait| {
        if time.get().is_zero() {
            assert!(wait <= SOON, "{wait:?}");
            time.set(SOON);
            let error = if fail {
                io::ErrorKind::BrokenPipe
            } else {
                io::ErrorKind::WouldBlock
            };
            return Err(error.into());
        }
        // The first two retire before resuming this same write.
        assert!(wait > SOON);
        assert_eq!(timers.session.borrow().next_deadline(), Some(FRAME_LIMIT));
        Ok(())
    });
    assert_eq!(result.is_err(), fail);
    assert_eq!(timers.take_close().unwrap().as_str(), r#"["CLOSE","page"]"#);
    assert!(timers.take_close().is_none());
}

fn check_write(fail: bool) {
    let mut worker = Worker::spawn(move |control, _| {
        let time = Cell::new(Duration::ZERO);
        let clock = || time.get();
        script(&Timers::new(&clock, &control), &time, fail);
        Ok(())
    })
    .unwrap();
    let next = |worker: &mut Worker| worker.recv_timeout(FRAME_LIMIT).unwrap().unwrap();
    assert!(matches!(next(&mut worker), Update::Expired(Timeout::Count(id)) if id=="first"));
    assert!(
        matches!(next(&mut worker), Update::Expired(Timeout::Subscription(id,_)) if id=="page")
    );
    worker.stop().unwrap();
}

#[test]
fn a_blocked_write_expires_earlier_requests_before_resuming() {
    check_write(false);
}

#[test]
fn a_failed_write_still_reports_earlier_expiries() {
    check_write(true);
}
