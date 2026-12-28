#![forbid(unsafe_code)]
use crate::relay::{by, serve, upgrade};
use ofw_nostr_net::{connect, Error, RelayUrl};
use std::{
    thread,
    time::{Duration, Instant},
};

#[test]
fn verified_upgrade_preserves_the_first_frame() {
    let (ep, task) = serve(|tls| {
        upgrade(tls);
        tls.write_all(b"\x81\x02ok").unwrap();
        tls.close_notify();
    });
    let mut c = connect(&ep, by()).unwrap();
    assert_eq!(c.read(by()).unwrap().as_str(), "ok");
    assert!(c.send(&"late".into(), Instant::now()).is_err());
    task.join().unwrap();
}

#[test]
fn elapsed_deadline_is_unreachable() {
    let ep = RelayUrl::parse("wss://localhost")
        .unwrap()
        .resolve("127.0.0.1".parse().unwrap())
        .unwrap();
    assert!(matches!(
        connect(&ep, Instant::now()),
        Err(Error::Unreachable)
    ));
}

#[test]
fn a_silent_upgrade_obeys_the_callers_shorter_deadline() {
    let (ep, task) = serve(|_| thread::sleep(Duration::from_millis(600)));
    let start = Instant::now();
    let result = connect(&ep, start + Duration::from_millis(200));
    assert!(matches!(result, Err(Error::Unreachable)));
    assert!(start.elapsed() < Duration::from_millis(550));
    task.join().unwrap();
}
