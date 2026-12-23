use super::*;
use crate::common::server::ServerTls;
use ofw_nostr_net::{MAX_PENDING, QUEUE_SIZE};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{sync_channel, SyncSender},
    Arc,
};

fn burst(tls: &mut ServerTls, ready: SyncSender<()>, due: Arc<AtomicBool>) {
    upgrade(tls);
    for index in 1..=MAX_PENDING {
        assert!(request(tls, 1).starts_with(br#"["REQ","#));
        if index % QUEUE_SIZE == 0 {
            ready.send(()).unwrap();
        }
    }
    due.store(true, Ordering::Release);
    for _ in 0..MAX_PENDING {
        assert!(request(tls, 1).starts_with(br#"["CLOSE","#));
    }
    ready.send(()).unwrap();
    text(tls, r#"["NOTICE","still connected"]"#);
    assert!(request(tls, 1).starts_with(br#"["COUNT","more","#));
    text(tls, r#"["COUNT","more",{"count":2}]"#);
    assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
}

#[test]
fn a_full_expiry_burst_preserves_the_connection_and_sends_all_closes() {
    let due = Arc::new(AtomicBool::new(false));
    let mark = due.clone();
    let (ready, ack) = sync_channel(1);
    let (ep, task) = serve(move |tls| burst(tls, ready, mark));
    let clock = move || WAIT * u32::from(due.load(Ordering::Acquire));
    let mut worker = Worker::start(ep, clock).unwrap();
    let tx = link(&mut worker);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    for index in 1..=MAX_PENDING {
        tx.send(Client::Req(&index.to_string(), Filter::new(&c)), WAIT)
            .unwrap();
        if index % QUEUE_SIZE == 0 {
            ack.recv_timeout(WAIT).unwrap();
        }
    }
    // Leave the output queue unread until every CLOSE reached the peer.
    ack.recv_timeout(WAIT).unwrap();
    check_burst(&mut worker);
    tx.send(Client::Count("more", Filter::new(&c)), WAIT * 2)
        .unwrap();
    assert!(matches!(
        next(&mut worker),
        Update::Reply(Relay::Count(_, 2, _))
    ));
    worker.stop().unwrap();
    task.join().unwrap();
}

fn check_burst(worker: &mut Worker) {
    let mut received = Vec::new();
    loop {
        match next(worker) {
            Update::Expired(Timeout::Subscription(id, _)) => received.push(id),
            Update::Reply(Relay::Notice(_)) => break,
            _ => panic!("unexpected update"),
        }
    }
    let mut expected: Vec<_> = (1..=MAX_PENDING).map(|i| i.to_string()).collect();
    expected.sort();
    assert_eq!(received, expected);
}

#[test]
fn a_reply_waiting_for_space_still_allows_expiry_and_stop() {
    let due = Arc::new(AtomicBool::new(false));
    let mark = due.clone();
    let (sent, start) = sync_channel(1);
    let (ep, task) = serve(move |tls| {
        upgrade(tls);
        assert!(request(tls, 1).starts_with(br#"["REQ","page","#));
        let notice = b"\x81\x0e[\"NOTICE\",\"x\"]";
        tls.write_all(&notice.repeat(QUEUE_SIZE)).unwrap();
        // A pong proves the worker enqueued every preceding notice.
        tls.write_all(b"\x89\x01p").unwrap();
        assert_eq!(request(tls, 10), b"p");
        tls.write_all(notice).unwrap();
        sent.send(()).unwrap();
        assert_eq!(request(tls, 1), br#"["CLOSE","page"]"#);
        sent.send(()).unwrap();
        assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
    });
    let clock = move || WAIT * u32::from(mark.load(Ordering::Acquire));
    let mut worker = Worker::start(ep, clock).unwrap();
    let tx = link(&mut worker);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    tx.send(Client::Req("page", Filter::new(&c)), WAIT).unwrap();
    start.recv_timeout(WAIT).unwrap();
    due.store(true, Ordering::Release);
    start.recv_timeout(WAIT).unwrap();
    worker.stop().unwrap();
    task.join().unwrap();
}
