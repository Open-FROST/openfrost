use super::*;
use ofw_nostr::{
    channel::{ChannelSecret, Scope},
    relay::{Client, Filter},
};

#[test]
fn only_the_idle_poll_waits_for_an_unrelated_pending_count() {
    let mut session = Session::default();
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    let soon = Duration::from_millis(10);
    session
        .send(Client::Count("first", Filter::new(&c)), soon)
        .unwrap();
    let cap = Instant::now() + FRAME_LIMIT;
    let clock = || Duration::ZERO;
    let start = Instant::now();
    let wake = deadline(&clock, session.next_deadline(), cap);
    assert!(wake >= start + soon && wake <= Instant::now() + soon);
    assert!(write_window(&clock, &session).unwrap().1 >= cap);
    let due = || soon;
    assert!(deadline(&due, session.next_deadline(), cap) <= Instant::now());
    assert_eq!(write_window(&due, &session), None);
    assert_eq!(session.tick(soon).len(), 1);
    assert!(write_window(&due, &session).unwrap().1 >= cap);
}

#[test]
fn clock_sampling_cost_comes_out_of_the_budget() {
    let session = Session::default();
    let now = Duration::from_secs(1);
    let left = Duration::from_millis(5);
    let clock = || {
        std::thread::sleep(left * 2);
        now
    };
    let start = Instant::now();
    let (sample, end) = write_window(&clock, &session).unwrap();
    assert_eq!(sample, now);
    assert!(end >= start + FRAME_LIMIT);
    assert!(end <= Instant::now() + FRAME_LIMIT - left);
}

#[test]
fn expired_subscriptions_share_one_close_budget() {
    check_close_updates(Duration::ZERO);
}

#[test]
fn newly_due_work_joins_the_batch_without_shortening_its_write_budget() {
    check_close_updates(Duration::from_millis(1));
}

fn check_close_updates(delay: Duration) {
    let mut worker = crate::Worker::spawn(move |control, _| {
        check_close_budget(&control, delay);
        Ok(())
    })
    .unwrap();
    for _ in 0..2 {
        assert!(matches!(
            worker.recv_timeout(FRAME_LIMIT),
            Ok(Some(Update::Expired(Timeout::Subscription(..))))
        ));
    }
    assert!(matches!(worker.recv_timeout(FRAME_LIMIT),
        Ok(Some(Update::Expired(Timeout::Count(id)))) if id == "third"));
    assert_eq!(worker.recv_timeout(FRAME_LIMIT).err(), Some(Error::Closed));
}

fn check_close_budget(control: &Control, delay: Duration) {
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    let now = Duration::from_secs(1);
    let time = std::cell::Cell::new(now);
    let clock = || time.get();
    let timers = Timers::new(&clock, control);
    let f = Filter::new(&c);
    let mut session = timers.session.borrow_mut();
    session.send(Client::Req("first", f), now).unwrap();
    session.send(Client::Req("second", f), now + delay).unwrap();
    session
        .send(Client::Count("third", f), now + delay)
        .unwrap();
    drop(session);
    let start = Instant::now();
    let mut ends = Vec::new();
    timers
        .drain(|_, end| {
            ends.push(end);
            time.set(now + delay);
            Ok(())
        })
        .unwrap();
    assert_eq!(ends.len(), 2);
    assert!(ends[0] >= start + FRAME_LIMIT);
    assert_eq!(ends[0], ends[1]);
}

#[test]
fn stale_count_skips_the_wire_and_leaves_capacity_for_the_next_command() {
    use ofw_nostr::session::Prepared;
    let mut session = Session::default();
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    let due = Duration::from_secs(1);
    let count = |id| Command {
        request: Prepared::new(Client::Count(id, Filter::new(&c))).unwrap(),
        due,
    };
    assert!(matches!(dispatch(&mut session, count("late"), due),
        Ok(Dispatch::Expired(Timeout::Count(id))) if id == "late"));
    assert_eq!(session.next_deadline(), None);
    assert!(matches!(
        dispatch(&mut session, count("next"), Duration::ZERO),
        Ok(Dispatch::Write(_))
    ));
    assert_eq!(session.next_deadline(), Some(due));
}

impl Timers<'_> {
    pub(crate) fn pending_count(&self, due: Duration) {
        let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
        self.session
            .borrow_mut()
            .send(Client::Count("soon", Filter::new(&c)), due)
            .unwrap();
    }
}

#[test]
fn an_elapsed_wake_keeps_an_immediate_poll_for_a_pending_count() {
    let mut worker = crate::Worker::spawn(|control, _| {
        let due = FRAME_LIMIT;
        let clock = || {
            // Force the transport wake to pass before the sample returns.
            std::thread::sleep(Duration::from_millis(1));
            due - Duration::from_nanos(1)
        };
        let timers = Timers::new(&clock, &control);
        timers.pending_count(due);
        let window = timers.read_window(IDLE_POLL, |_, _| panic!("unexpected CLOSE"))?;
        let (end, idle) = window.expect("check for ready input");
        let now = Instant::now();
        assert!(idle <= now && now < end);
        assert_eq!(timers.session.borrow().next_deadline(), Some(due));
        let wait =
            timers.wait_for_space(&mut None, Instant::now, |_, _| panic!("unexpected CLOSE"))?;
        assert!(wait >= CLOCK_POLL && wait <= IDLE_POLL, "{wait:?}");
        Ok(())
    })
    .unwrap();
    assert_eq!(worker.recv_timeout(FRAME_LIMIT).err(), Some(Error::Closed));
}

fn publication() -> ofw_nostr::event::Event {
    use ofw_nostr::event::{Draft, Identity};
    let draft = Draft {
        created_at: 1,
        kind: 4,
        tags: vec![],
        content: "accepted".into(),
    };
    Identity::from_bytes(&[1; 32])
        .unwrap()
        .sign(draft, &mut |bytes| {
            bytes.fill(7);
            Ok(())
        })
        .unwrap()
}

fn failed_close(control: &Control, event: ofw_nostr::event::Event) -> Result<(), Error> {
    use crate::transport::IoTimer;
    let id = event.id();
    let timers = Timers::new(&|| FRAME_LIMIT, control);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    let mut session = timers.session.borrow_mut();
    session
        .send(Client::Req("page", Filter::new(&c)), FRAME_LIMIT)
        .unwrap();
    session
        .send(Client::Event(&event), FRAME_LIMIT * 2)
        .unwrap();
    drop(session);
    // The subscription expires between fragments of the OK.
    (&timers).wait()?;
    let hex: String = id.iter().map(|byte| format!("{byte:02x}")).collect();
    let frame = format!(r#"["OK","{hex}",true,""]"#);
    timers.complete(Some(frame.into()), |close, _| {
        assert_eq!(close.as_str(), r#"["CLOSE","page"]"#);
        Err(Error::TimedOut)
    })
}

#[test]
fn a_completed_ok_survives_a_failed_deferred_close_with_space_available() {
    use ofw_nostr::relay::Relay;
    let event = publication();
    let id = event.id();
    let mut worker = crate::Worker::spawn(move |control, _| failed_close(&control, event)).unwrap();
    assert!(matches!(worker.recv_timeout(FRAME_LIMIT),
        Ok(Some(Update::Expired(Timeout::Subscription(key, _)))) if key == "page"));
    assert!(matches!(worker.recv_timeout(FRAME_LIMIT),
        Ok(Some(Update::Reply(Relay::Ok(key, true, _)))) if key == id));
    assert_eq!(
        worker.recv_timeout(FRAME_LIMIT).err(),
        Some(Error::TimedOut)
    );
}

#[test]
fn expiry_in_read_window_defers_input_until_delivery() {
    let (sent, seen) = mpsc::sync_channel(0);
    let worker = crate::Worker::spawn(move |control, _| {
        for _ in 0..QUEUE_SIZE {
            control.emit(Update::Unreachable)?;
        }
        let timers = Timers::new(&|| FRAME_LIMIT, &control);
        timers.pending_count(FRAME_LIMIT);
        let window = timers.read_window(IDLE_POLL, |_, _| panic!("unexpected CLOSE"))?;
        assert!(control.holding());
        sent.send(window.is_none()).unwrap();
        Ok(())
    })
    .unwrap();
    assert!(
        seen.recv_timeout(FRAME_LIMIT).unwrap(),
        "started another read"
    );
    worker.stop().unwrap();
}

#[test]
fn the_caller_clock_can_expire_work_while_a_reply_is_held() {
    use std::cell::Cell;
    let (held, ready) = mpsc::sync_channel(0);
    let (closed, seen) = mpsc::sync_channel(0);
    let worker = crate::Worker::spawn(move |control, _| {
        let now = Cell::new(Duration::ZERO);
        let clock = || now.get();
        let timers = Timers::new(&clock, &control);
        hold_notice(&timers)?;
        assert!(control.holding());
        held.send(()).unwrap();
        now.set(FRAME_LIMIT);
        timers.finish_step(Ok(()), |frame, _| {
            assert_eq!(frame.as_str(), r#"["CLOSE","page"]"#);
            closed.send(()).unwrap();
            Ok(())
        })
    })
    .unwrap();
    ready.recv_timeout(FRAME_LIMIT).unwrap();
    seen.recv_timeout(FRAME_LIMIT).unwrap();
    worker.stop().unwrap();
}

fn hold_notice(timers: &Timers<'_>) -> Result<(), Error> {
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    timers
        .session
        .borrow_mut()
        .send(Client::Req("page", Filter::new(&c)), FRAME_LIMIT)
        .unwrap();
    for _ in 0..QUEUE_SIZE {
        timers.control.emit(Update::Unreachable)?;
    }
    let notice = r#"["NOTICE","held"]"#;
    timers.complete(Some(notice.into()), |_, _| panic!("early CLOSE"))
}
