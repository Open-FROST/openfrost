use super::*;
use ofw_nostr::{
    channel::{ChannelSecret, Scope},
    relay::{Client, Filter},
};

#[test]
fn a_pending_count_shortens_all_io_even_for_a_later_publication() {
    let mut session = Session::default();
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    let soon = Duration::from_millis(60);
    session
        .send(Client::Count("first", Filter::new(&c)), soon)
        .unwrap();
    let cap = Instant::now() + FRAME_LIMIT;
    let clock = || Duration::ZERO;
    for command in [None, Some(Duration::MAX), Some(soon / 2)] {
        let latest = command.unwrap_or(soon).min(soon);
        let start = Instant::now();
        let end = deadline(&clock, &session, command, cap);
        assert!(end >= start + latest);
        assert!(end <= Instant::now() + latest);
    }
    let end = deadline(&|| soon, &session, None, cap);
    assert!(end <= Instant::now());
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
    let end = deadline(
        &clock,
        &session,
        Some(now + left),
        Instant::now() + FRAME_LIMIT,
    );
    assert!(end <= Instant::now());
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
