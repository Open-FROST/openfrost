use super::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::sync_channel,
    Arc,
};

const LATE: Duration = Duration::from_millis(500);

fn late_page(tls: &mut ServerTls) {
    upgrade(tls);
    assert!(request(tls, 1).starts_with(br#"["REQ","soon","#));
    assert!(request(tls, 1).starts_with(br#"["REQ","page","#));
    let event = event();
    let message = format!(r#"["EVENT","page",{}]"#, event.json().as_str());
    // Send just the first WebSocket byte, then finish after the other
    // subscription expires. The page's deadline is still well ahead.
    tls.write_all(&[0x81]).unwrap();
    std::thread::sleep(LATE);
    let mut tail = vec![126];
    tail.extend_from_slice(&u16::try_from(message.len()).unwrap().to_be_bytes());
    tail.extend_from_slice(message.as_bytes());
    tls.write_all(&tail).unwrap();
    assert_eq!(request(tls, 1), br#"["CLOSE","soon"]"#);
    text(tls, r#"["EOSE","soon"]"#);
    text(tls, r#"["EOSE","page"]"#);
    assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
}

#[test]
fn a_late_page_event_survives_an_unrelated_subscription_timeout() {
    let (ep, task) = serve(late_page);
    let start = Instant::now();
    let mut worker = Worker::start(ep, move || start.elapsed()).unwrap();
    let link = connected(&mut worker);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    let due = start.elapsed() + Duration::from_millis(300);
    link.send(Client::Req("soon", Filter::new(&c)), due)
        .unwrap();
    link.send(Client::Req("page", Filter::new(&c)), due + WAIT)
        .unwrap();
    assert!(matches!(next(&mut worker),Update::Expired(Timeout::Subscription(id,_)) if id=="soon"));
    assert!(
        matches!(next(&mut worker),Update::Reply(Relay::Event(id,item)) if id=="page" && item.id()==event().id())
    );
    assert!(matches!(next(&mut worker),Update::Reply(Relay::Eose(id,_)) if id=="page"));
    worker.stop().unwrap();
    task.join().unwrap();
}

#[test]
fn a_ping_in_progress_finishes_and_gets_a_pong_after_the_count_is_due() {
    let (mut worker, task) = counting(|tls| {
        tls.write_all(b"\x89\x01").unwrap();
        std::thread::sleep(LATE);
        tls.write_all(b"x").unwrap();
        assert_eq!(request(tls, 10), b"x");
        text(tls, r#"["NOTICE","alive"]"#);
        assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
    });
    assert!(matches!(next(&mut worker),Update::Expired(Timeout::Count(id)) if id=="soon"));
    assert!(matches!(next(&mut worker), Update::Reply(Relay::Notice(_))));
    worker.stop().unwrap();
    task.join().unwrap();
}

#[test]
fn stopping_with_a_count_one_tick_from_expiry_sends_both_closes() {
    let near = Arc::new(AtomicBool::new(false));
    let mark = near.clone();
    let (ep, task) = serve(move |tls| {
        upgrade(tls);
        assert!(request(tls, 1).starts_with(br#"["COUNT","soon","#));
        mark.store(true, Ordering::Release);
        assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
        assert_eq!(tls.read_some(&mut [0]).unwrap(), 0);
    });
    let (seen, ready) = sync_channel(1);
    // Keep the count pending during stop. Its last nanosecond cannot
    // cover even the first deadline check on the normal close path.
    let mut worker = Worker::start(ep, move || {
        if !near.load(Ordering::Acquire) {
            return Duration::ZERO;
        }
        let _ = seen.try_send(());
        WAIT - Duration::from_nanos(1)
    })
    .unwrap();
    let link = connected(&mut worker);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    link.send(Client::Count("soon", Filter::new(&c)), WAIT)
        .unwrap();
    ready.recv_timeout(WAIT).unwrap();
    worker.stop().unwrap();
    task.join().unwrap();
}

#[test]
fn a_ready_count_reply_arrives_one_tick_before_expiry() {
    let (ep, task) = serve(|tls| {
        upgrade(tls);
        assert!(request(tls, 1).starts_with(br#"["COUNT","soon","#));
        text(tls, r#"["COUNT","soon",{"count":1}]"#);
        assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
    });
    // The transport wake elapses between clock samples. The session
    // clock stays one tick before expiry until the reply is accepted.
    let mut worker = Worker::start(ep, || WAIT - Duration::from_nanos(1)).unwrap();
    let link = connected(&mut worker);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    link.send(Client::Count("soon", Filter::new(&c)), WAIT)
        .unwrap();
    assert!(matches!(next(&mut worker), Update::Reply(Relay::Count(id, 1, _)) if id == "soon"));
    worker.stop().unwrap();
    task.join().unwrap();
}

fn idle_samples(left: Duration) -> usize {
    use std::sync::atomic::AtomicUsize;
    const SAMPLE: Duration = Duration::from_millis(100);
    let (sent, ready) = sync_channel(0);
    let (ep, task) = serve(move |tls| {
        upgrade(tls);
        assert!(request(tls, 1).starts_with(br#"["COUNT","soon","#));
        sent.send(()).unwrap();
        assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
    });
    let samples = Arc::new(AtomicUsize::new(0));
    let count = samples.clone();
    let mut worker = Worker::start(ep, move || {
        count.fetch_add(1, Ordering::Relaxed);
        WAIT - left
    })
    .unwrap();
    let link = connected(&mut worker);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    link.send(Client::Count("soon", Filter::new(&c)), WAIT)
        .unwrap();
    ready.recv_timeout(WAIT).unwrap();
    let start = samples.load(Ordering::Relaxed);
    std::thread::sleep(SAMPLE);
    let calls = samples.load(Ordering::Relaxed) - start;
    worker.stop().unwrap();
    task.join().unwrap();
    calls
}

#[test]
fn an_idle_worker_does_not_spin_one_tick_before_expiry() {
    const MAX_SAMPLES: usize = 1024;
    let samples = [1, 1_000, 10_000].map(|ns| idle_samples(Duration::from_nanos(ns)));
    assert!(samples.iter().all(|&n| n < MAX_SAMPLES), "{samples:?}");
}
