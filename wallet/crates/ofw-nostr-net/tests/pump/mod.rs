#![forbid(unsafe_code)]

use crate::{
    common::server::ServerTls,
    relay::{request, serve, text, upgrade},
};
use ofw_nostr::{
    channel::{ChannelSecret, Scope},
    event::{Draft, Event, Identity},
    relay::{Client, Filter, Relay},
    session::Timeout,
};
use ofw_nostr_net::{Link, Update, Worker};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(4);

fn event() -> Event {
    let draft = Draft {
        created_at: 1,
        kind: 4,
        tags: vec![],
        content: "wire fixture".into(),
    };
    Identity::from_bytes(&[1; 32])
        .unwrap()
        .sign(draft, &mut |b| {
            b.fill(7);
            Ok(())
        })
        .unwrap()
}

fn exchange(tls: &mut ServerTls) {
    upgrade(tls);
    assert!(request(tls, 1).starts_with(br#"["REQ","page","#));
    let e = event();
    text(tls, r#"["EOSE","unknown"]"#);
    text(tls, &format!(r#"["EVENT","page",{}]"#, e.json().as_str()));
    text(tls, r#"["EOSE","page"]"#);
    assert_eq!(
        request(tls, 1),
        Client::Event(&e).encode().unwrap().as_bytes()
    );
    let id: String = e.id().iter().map(|b| format!("{b:02x}")).collect();
    text(tls, &format!(r#"["OK","{id}",true,"sent"]"#));
    assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
}

fn next(worker: &mut Worker) -> Update {
    worker.recv_timeout(WAIT).unwrap().expect("worker event")
}

fn connected(worker: &mut Worker) -> Link {
    let Update::Connected(link) = next(worker) else {
        panic!("connection expected")
    };
    link
}

#[test]
fn subscribe_receive_publish_and_cleanly_close() {
    let (ep, task) = serve(exchange);
    let start = Instant::now();
    let mut worker = Worker::start(ep, move || start.elapsed()).unwrap();
    let link = connected(&mut worker);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    link.send(Client::Req("page", Filter::new(&c)), WAIT)
        .unwrap();
    let e = event();
    assert!(
        matches!(next(&mut worker),Update::Reply(Relay::Event(id,item)) if id=="page" && e.id()==item.id())
    );
    assert!(matches!(next(&mut worker), Update::Reply(Relay::Eose(..))));
    link.send(Client::Event(&e), WAIT).unwrap();
    assert!(matches!(next(&mut worker),Update::Reply(Relay::Ok(id,true,_)) if id==e.id()));
    worker.stop().unwrap();
    task.join().unwrap();
    assert!(link.send(Client::Event(&e), WAIT).is_err());
}

#[test]
fn idle_timeouts_use_the_callers_clock_and_close_the_subscription() {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    let expired = Arc::new(AtomicBool::new(false));
    let mark = expired.clone();
    let (ep, task) = serve(move |tls| {
        upgrade(tls);
        assert!(request(tls, 1).starts_with(br#"["REQ","quiet","#));
        mark.store(true, Ordering::Release);
        assert_eq!(request(tls, 1), br#"["CLOSE","quiet"]"#);
        text(tls, r#"["EOSE","quiet"]"#);
        text(tls, r#"["NOTICE","after"]"#);
        assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
    });
    let clock = move || WAIT * u32::from(expired.load(Ordering::Acquire));
    let mut worker = Worker::start(ep, clock).unwrap();
    let link = connected(&mut worker);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    link.send(Client::Req("quiet", Filter::new(&c)), WAIT)
        .unwrap();
    assert!(
        matches!(next(&mut worker),Update::Expired(Timeout::Subscription(id,_)) if id=="quiet")
    );
    assert!(matches!(next(&mut worker), Update::Reply(Relay::Notice(_))));
    worker.stop().unwrap();
    task.join().unwrap();
}

#[test]
fn shutdown_interrupts_an_incomplete_message() {
    use std::sync::mpsc::sync_channel;
    let (sent, started) = sync_channel(1);
    let (done, finish) = sync_channel(1);
    let (ep, task) = serve(move |tls| {
        upgrade(tls);
        tls.write_all(b"\x81\x10x").unwrap();
        sent.send(()).unwrap();
        let _ = finish.recv_timeout(WAIT);
    });
    let start = Instant::now();
    let mut worker = Worker::start(ep, move || start.elapsed()).unwrap();
    let _link = connected(&mut worker);
    started.recv_timeout(WAIT).unwrap();
    assert!(worker
        .recv_timeout(Duration::from_millis(100))
        .unwrap()
        .is_none());
    let begin = Instant::now();
    let result = worker.stop();
    let elapsed = begin.elapsed();
    done.send(()).unwrap();
    task.join().unwrap();
    assert!(elapsed < Duration::from_millis(600), "{elapsed:?}");
    result.unwrap();
}

#[test]
fn a_ping_cannot_hold_a_queued_command() {
    let (sent, pong) = std::sync::mpsc::sync_channel(1);
    let (ep, task) = serve(move |tls| {
        upgrade(tls);
        tls.write_all(b"\x89\x01x").unwrap();
        assert_eq!(request(tls, 10), b"x");
        sent.send(()).unwrap();
        assert!(request(tls, 1).starts_with(br#"["COUNT","one","#));
        text(tls, r#"["COUNT","one",{"count":1}]"#);
        assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
    });
    let start = Instant::now();
    let mut worker = Worker::start(ep, move || start.elapsed()).unwrap();
    let link = connected(&mut worker);
    pong.recv_timeout(WAIT).unwrap();
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    link.send(Client::Count("one", Filter::new(&c)), WAIT)
        .unwrap();
    assert!(matches!(
        next(&mut worker),
        Update::Reply(Relay::Count(_, 1, _))
    ));
    worker.stop().unwrap();
    task.join().unwrap();
}

fn counting(
    handler: impl FnOnce(&mut ServerTls) + Send + 'static,
) -> (Worker, std::thread::JoinHandle<()>) {
    let (ep, task) = serve(move |tls| {
        upgrade(tls);
        assert!(request(tls, 1).starts_with(br#"["COUNT","soon","#));
        handler(tls);
    });
    let start = Instant::now();
    let mut worker = Worker::start(ep, move || start.elapsed()).unwrap();
    let link = connected(&mut worker);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    let due = start.elapsed() + Duration::from_millis(300);
    link.send(Client::Count("soon", Filter::new(&c)), due)
        .unwrap();
    (worker, task)
}

#[test]
fn quiet_poll_expires_the_count_and_keeps_the_connection_usable() {
    let (mut worker, task) = counting(|tls| {
        assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
    });
    assert!(matches!(next(&mut worker), Update::Expired(Timeout::Count(id)) if id=="soon"));
    worker.stop().unwrap();
    task.join().unwrap();
}

#[test]
fn a_stalled_frame_fails_only_at_its_own_deadline() {
    const BEFORE_FRAME_TIMEOUT: Duration = Duration::from_secs(1);
    let (mut worker, task) = counting(|tls| {
        tls.write_all(&[0x81]).unwrap();
        let _ = tls.read_some(&mut [0]);
    });
    let start = Instant::now();
    // The COUNT expires while the frame is still pending. The next
    // receive must see the frame timeout, with no duplicate expiry.
    assert!(matches!(
        worker.recv_timeout(BEFORE_FRAME_TIMEOUT),
        Ok(Some(Update::Expired(Timeout::Count(id)))) if id == "soon"
    ));
    assert_eq!(
        worker.recv_timeout(WAIT).err(),
        Some(ofw_nostr_net::Error::TimedOut)
    );
    assert!(start.elapsed() >= BEFORE_FRAME_TIMEOUT);
    assert!(start.elapsed() < WAIT);
    task.join().unwrap();
}

mod closing;
mod deadlines;
