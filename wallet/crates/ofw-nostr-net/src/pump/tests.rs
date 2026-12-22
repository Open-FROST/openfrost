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
    let mut session = Session::default();
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    let now = Duration::from_secs(1);
    for id in ["first", "second"] {
        session.send(Client::Req(id, Filter::new(&c)), now).unwrap();
    }
    let clock = || now;
    let mut batch = expired(&mut session, &clock);
    let (Timeout::Subscription(..), first) = batch.next().unwrap() else {
        panic!("expected first subscription")
    };
    std::thread::sleep(Duration::from_millis(2));
    let (Timeout::Subscription(..), second) = batch.next().unwrap() else {
        panic!("expected second subscription")
    };
    assert_eq!(second, first);
    assert!(batch.next().is_none());
}

#[test]
fn newly_due_work_joins_the_batch_without_shortening_its_write_budget() {
    let mut session = Session::default();
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    let now = Duration::from_secs(1);
    for id in ["first", "second"] {
        session.send(Client::Req(id, Filter::new(&c)), now).unwrap();
    }
    let later = now + Duration::from_millis(1);
    session
        .send(Client::Count("third", Filter::new(&c)), later)
        .unwrap();
    let time = std::cell::Cell::new(now);
    let clock = || time.get();
    let start = Instant::now();
    let mut batch = expired(&mut session, &clock);
    let (Timeout::Subscription(..), end) = batch.next().unwrap() else {
        panic!("first CLOSE")
    };
    assert!(end >= start + FRAME_LIMIT);
    time.set(later);
    let (Timeout::Subscription(..), second) = batch.next().unwrap() else {
        panic!("second CLOSE")
    };
    assert_eq!(second, end);
    assert!(matches!(batch.next(),Some((Timeout::Count(id),_)) if id=="third"));
    assert!(batch.next().is_none());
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
