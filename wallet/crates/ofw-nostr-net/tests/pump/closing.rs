use super::*;
use ofw_nostr_net::Error;
use std::{
    io::ErrorKind,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

fn close_during_count(close: bool, expected: Error) {
    let due = Arc::new(AtomicBool::new(false));
    let mark = due.clone();
    let (ep, task) = serve(move |tls| {
        upgrade(tls);
        assert!(request(tls, 1).starts_with(br#"["COUNT","soon","#));
        // The first header byte keeps the worker inside this poll.
        tls.write_all(&[0x88]).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        mark.store(true, Ordering::Release);
        if close {
            tls.write_all(&[0]).unwrap();
            assert!(request(tls, 8).is_empty());
        } else {
            tls.close_notify();
        }
    });
    let clock = move || WAIT * u32::from(due.load(Ordering::Acquire));
    let mut worker = Worker::start(ep, clock).unwrap();
    let link = connected(&mut worker);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    link.send(Client::Count("soon", Filter::new(&c)), WAIT)
        .unwrap();
    assert!(matches!(next(&mut worker), Update::Expired(Timeout::Count(id)) if id == "soon"));
    assert_eq!(worker.recv_timeout(WAIT).err(), Some(expected));
    task.join().unwrap();
}

#[test]
fn count_expires_during_tls_close_notify() {
    close_during_count(false, Error::Io(ErrorKind::UnexpectedEof));
}

#[test]
fn count_expires_during_websocket_close() {
    close_during_count(true, Error::Closed);
}
