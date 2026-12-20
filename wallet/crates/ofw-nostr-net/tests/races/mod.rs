#![forbid(unsafe_code)]
use crate::relay::{request, serve, text, upgrade};
use ofw_nostr::{
    channel::{ChannelSecret, Scope},
    relay::{Client, Filter, Relay},
    session::Timeout,
};
use ofw_nostr_net::{Link, Update, Worker};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(4);

fn next(worker: &mut Worker) -> Update {
    worker.recv_timeout(WAIT).unwrap().expect("worker update")
}

fn link(worker: &mut Worker) -> Link {
    let Update::Connected(link) = next(worker) else {
        panic!("missing link")
    };
    link
}

fn redundant_close(local: bool) {
    let (ep, task) = serve(move |tls| {
        upgrade(tls);
        assert!(request(tls, 1).starts_with(br#"["REQ","page","#));
        if local {
            assert_eq!(request(tls, 1), br#"["CLOSE","page"]"#);
        } else {
            text(tls, r#"["CLOSED","page","blocked: denied"]"#);
        }
        // An obsolete CLOSE must not appear on the wire.
        assert!(request(tls, 1).starts_with(br#"["COUNT","keep","#));
        text(tls, r#"["COUNT","keep",{"count":4}]"#);
        assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
    });
    run_close(ep, local);
    task.join().unwrap();
}

fn run_close(ep: ofw_nostr_net::Endpoint, local: bool) {
    let start = Instant::now();
    let mut worker = Worker::start(ep, move || start.elapsed()).unwrap();
    let tx = link(&mut worker);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    let due = if local {
        start.elapsed() + Duration::from_millis(200)
    } else {
        WAIT
    };
    tx.send(Client::Req("page", Filter::new(&c)), due).unwrap();
    check_retired(&mut worker, local);
    tx.send(Client::Close("page"), Duration::ZERO).unwrap();
    tx.send(Client::Count("keep", Filter::new(&c)), WAIT)
        .unwrap();
    assert!(matches!(
        next(&mut worker),
        Update::Reply(Relay::Count(_, 4, _))
    ));
    worker.stop().unwrap();
}

fn check_retired(worker: &mut Worker, local: bool) {
    if local {
        assert!(matches!(
            next(worker),
            Update::Expired(Timeout::Subscription(..))
        ));
    } else {
        assert!(matches!(next(worker), Update::Reply(Relay::Closed(..))));
    }
}

#[test]
fn redundant_close_after_closed_preserves_the_session() {
    redundant_close(false);
}

#[test]
fn redundant_close_after_expiry_preserves_the_session() {
    redundant_close(true);
}

#[test]
fn an_expired_queued_send_cannot_write_a_tls_alert() {
    let (ep, task) = serve(|tls| {
        upgrade(tls);
        assert!(tls.read_some(&mut [0]).is_err());
    });
    let mut worker = Worker::start(ep, || Duration::ZERO).unwrap();
    let tx = link(&mut worker);
    let c = ChannelSecret::from_bytes(&[2; 16]).channel(Scope::Protocol);
    tx.send(Client::Count("expired", Filter::new(&c)), Duration::ZERO)
        .unwrap();
    assert_eq!(
        worker.recv_timeout(WAIT).err(),
        Some(ofw_nostr_net::Error::TimedOut)
    );
    task.join().unwrap();
}

#[test]
fn implicit_drop_cannot_spend_a_previous_reads_budget() {
    let (ep, task) = serve(|tls| {
        upgrade(tls);
        text(tls, "ready");
        assert!(tls.read_some(&mut [0]).is_err());
    });
    let mut conn = ofw_nostr_net::connect(&ep, Instant::now() + WAIT).unwrap();
    assert_eq!(conn.read(Instant::now() + WAIT).unwrap().as_str(), "ready");
    drop(conn);
    task.join().unwrap();
}

#[test]
fn an_explicit_close_can_send_both_close_frames() {
    let (ep, task) = serve(|tls| {
        upgrade(tls);
        assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
        assert_eq!(tls.read_some(&mut [0]).unwrap(), 0);
    });
    let conn = ofw_nostr_net::connect(&ep, Instant::now() + WAIT).unwrap();
    conn.close(Instant::now() + WAIT).unwrap();
    task.join().unwrap();
}

#[test]
fn an_on_time_count_is_ignored_if_the_session_expires_before_delivery() {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    let expired = Arc::new(AtomicBool::new(false));
    let clock = expired.clone();
    let (ep, task) = serve(move |tls| {
        upgrade(tls);
        assert!(request(tls, 1).starts_with(br#"["COUNT","soon","#));
        expired.store(true, Ordering::Release);
        text(tls, r#"["COUNT","soon",{"count":9}]"#);
        text(tls, r#"["NOTICE","still here"]"#);
        assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
    });
    let mut worker =
        Worker::start(ep, move || WAIT * u32::from(clock.load(Ordering::Acquire))).unwrap();
    let tx = link(&mut worker);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    tx.send(Client::Count("soon", Filter::new(&c)), WAIT)
        .unwrap();
    assert!(matches!(
        next(&mut worker),
        Update::Expired(Timeout::Count(_))
    ));
    assert!(matches!(next(&mut worker), Update::Reply(Relay::Notice(_))));
    worker.stop().unwrap();
    task.join().unwrap();
}

#[test]
fn a_delayed_clock_sample_cannot_extend_a_queued_send() {
    let (release, ready) = std::sync::mpsc::sync_channel(1);
    let (ep, task) = serve(|tls| {
        upgrade(tls);
        assert!(tls.read_some(&mut [0]).is_err());
    });
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = AtomicUsize::new(0);
    let mut worker = Worker::start(ep, move || {
        match calls.fetch_add(1, Ordering::Relaxed) {
            0 => ready.recv_timeout(WAIT).unwrap(),
            1 => std::thread::sleep(Duration::from_millis(80)),
            _ => return WAIT,
        }
        Duration::ZERO
    })
    .unwrap();
    let tx = link(&mut worker);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    let due = Duration::from_millis(20);
    tx.send(Client::Count("soon", Filter::new(&c)), due)
        .unwrap();
    release.send(()).unwrap();
    assert_eq!(
        worker.recv_timeout(WAIT).err(),
        Some(ofw_nostr_net::Error::TimedOut)
    );
    task.join().unwrap();
}

mod burst;
mod pressure;
