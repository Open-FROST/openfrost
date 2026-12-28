use super::*;
use std::sync::{mpsc, OnceLock};

const BURST: usize = ofw_nostr_net::QUEUE_SIZE;
const BUDGET: Duration = Duration::from_millis(250);
const ARRIVAL: Duration = Duration::from_millis(50);

#[test]
fn quiet_relay_does_not_cost_one_idle_wait_per_command() {
    let (ep, task) = serve(|tls| {
        upgrade(tls);
        for i in 0..BURST {
            let prefix = format!(r#"["COUNT","{i}","#);
            assert!(request(tls, 1).starts_with(prefix.as_bytes()));
        }
        text(tls, r#"["NOTICE","received"]"#);
        assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
    });
    run_burst(ep);
    task.join().unwrap();
}

fn run_burst(ep: ofw_nostr_net::Endpoint) {
    let (release, ready) = mpsc::sync_channel(1);
    let start = OnceLock::new();
    let mut worker = Worker::start(ep, move || {
        start
            .get_or_init(|| {
                ready.recv_timeout(WAIT).unwrap();
                Instant::now()
            })
            .elapsed()
    })
    .unwrap();
    let tx = link(&mut worker);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    for i in 0..BURST {
        tx.send(Client::Count(&i.to_string(), Filter::new(&c)), BUDGET)
            .unwrap();
    }
    release.send(()).unwrap();
    assert!(matches!(next(&mut worker), Update::Reply(Relay::Notice(_))));
    worker.stop().unwrap();
}

fn stale(tx: &Link, filter: Filter<'_>) {
    let end = Instant::now() + WAIT;
    loop {
        match tx.send(Client::Count("stale", filter), Duration::ZERO) {
            Ok(()) => return,
            Err(ofw_nostr_net::Error::Full) if Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(1));
            }
            result => panic!("queue stalled: {result:?}"),
        }
    }
}

fn ready_input(tx: &Link, worker: &mut Worker, filter: Filter<'_>) {
    // Give the worker a slot at a time, keeping stale commands available.
    const TURN: Duration = Duration::from_millis(10);
    for _ in 0..=BURST {
        assert!(matches!(next(worker), Update::Expired(Timeout::Count(id)) if id == "stale"));
        std::thread::sleep(TURN);
        let sent = tx.send(Client::Count("stale", filter), Duration::ZERO);
        assert!(matches!(sent, Ok(()) | Err(ofw_nostr_net::Error::Full)));
    }
    assert!(matches!(next(worker), Update::Reply(Relay::Count(id, 1, _)) if id == "ready"));
}

#[test]
fn a_held_local_expiry_preserves_the_input_turn() {
    let (start, wait) = mpsc::sync_channel(0);
    let (sent, ready) = mpsc::sync_channel(0);
    let (ep, task) = serve(move |tls| {
        upgrade(tls);
        assert!(request(tls, 1).starts_with(br#"["COUNT","ready","#));
        wait.recv_timeout(WAIT).unwrap();
        text(tls, r#"["COUNT","ready",{"count":1}]"#);
        sent.send(()).unwrap();
        assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
    });
    let mut worker = Worker::start(ep, || Duration::ZERO).unwrap();
    let tx = link(&mut worker);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    let filter = Filter::new(&c);
    tx.send(Client::Count("ready", filter), WAIT).unwrap();
    // Both channels are full and one local expiry is in flight.
    for _ in 0..=BURST * 2 {
        stale(&tx, filter);
    }
    start.send(()).unwrap();
    ready.recv_timeout(WAIT).unwrap();
    // The relay's write can return before the bytes reach the worker's socket.
    std::thread::sleep(ARRIVAL);
    ready_input(&tx, &mut worker, filter);
    worker.stop().unwrap();
    task.join().unwrap();
}
