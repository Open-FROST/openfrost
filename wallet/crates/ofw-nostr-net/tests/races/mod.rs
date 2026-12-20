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
