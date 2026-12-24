#![forbid(unsafe_code)]
use crate::{
    common::{
        cert_gen::{make_ca_and_localhost_server, now_unix},
        server::{accept_with_cancel, spawn_server, ServerOpts, ServerTls},
    },
    relay::{request, serve, text, upgrade},
};
use ofw_nostr::relay::{Client, Relay};
use ofw_nostr_net::{Endpoint, Error, Pool, RelayUrl, Update, CONNECT_LIMIT};
use std::{
    io,
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(5);
const DAY: u64 = 86_400;

fn lower(buf: &mut [u8]) -> io::Result<()> {
    buf.fill(0);
    Ok(())
}

fn endpoint(addr: SocketAddr) -> Endpoint {
    RelayUrl::parse(&format!("wss://localhost:{}/relay?k=v", addr.port()))
        .unwrap()
        .resolve(addr.ip())
        .unwrap()
}

fn next(pool: &mut Pool, index: usize) -> Update {
    pool.worker(index)
        .unwrap()
        .recv_timeout(WAIT)
        .unwrap()
        .expect("pool event")
}

fn dropping() -> (Endpoint, Arc<AtomicBool>, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let ep = endpoint(listener.local_addr().unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let cancel = stop.clone();
    let task = thread::spawn(move || {
        while let Some(stream) = accept_with_cancel(&listener, &cancel, WAIT) {
            drop(stream);
        }
    });
    (ep, stop, task)
}

#[test]
fn a_failing_relay_does_not_hold_the_other_worker() {
    let (bad, cancel, drops) = dropping();
    let (good, peer) = serve(|tls| {
        upgrade(tls);
        text(tls, r#"["NOTICE","up"]"#);
        assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
    });
    let start = Instant::now();
    let mut pool = Pool::start(vec![bad, good], move || start.elapsed(), lower).unwrap();
    assert!(matches!(next(&mut pool, 1), Update::Connected(_)));
    assert!(matches!(
        next(&mut pool, 1),
        Update::Reply(Relay::Notice(_))
    ));
    for ms in [125, 250, 500] {
        assert!(
            matches!(next(&mut pool,0), Update::Retry{after,..} if after==Duration::from_millis(ms))
        );
    }
    while !matches!(next(&mut pool, 0), Update::Unreachable) {}
    assert!(start.elapsed() >= CONNECT_LIMIT);
    let stopping = Instant::now();
    pool.stop().unwrap();
    assert!(stopping.elapsed() < Duration::from_millis(600));
    cancel.store(true, Ordering::Release);
    drops.join().unwrap();
    peer.join().unwrap();
}

#[test]
fn entropy_failure_is_terminal_without_fallback() {
    let (bad, cancel, task) = dropping();
    let mut pool = Pool::start(
        vec![bad],
        || Duration::ZERO,
        |_| Err(io::ErrorKind::Other.into()),
    )
    .unwrap();
    assert!(matches!(
        pool.worker(0).unwrap().recv_timeout(WAIT),
        Err(Error::Entropy)
    ));
    pool.stop().unwrap();
    cancel.store(true, Ordering::Release);
    task.join().unwrap();
}

// Present the two one-shot TLS fixtures at one stable address.
fn forward(listener: &TcpListener, upstream: SocketAddr) {
    let client = accept_with_cancel(listener, &AtomicBool::new(false), WAIT).unwrap();
    let server = TcpStream::connect_timeout(&upstream, WAIT).unwrap();
    for s in [&client, &server] {
        s.set_read_timeout(Some(WAIT)).unwrap();
        s.set_write_timeout(Some(WAIT)).unwrap();
    }
    thread::scope(|scope| {
        scope.spawn(|| copy(&client, &server));
        copy(&server, &client);
    });
}

fn copy(mut src: &TcpStream, mut dst: &TcpStream) {
    let _ = io::copy(&mut src, &mut dst);
    let _ = dst.shutdown(Shutdown::Write);
}

fn two_sessions() -> (Endpoint, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let ep = endpoint(listener.local_addr().unwrap());
    let now = now_unix();
    let (ca1, id1) = make_ca_and_localhost_server(now - DAY, now + DAY);
    let (ca2, id2) = make_ca_and_localhost_server(now - DAY, now + DAY);
    let (first, a) = spawn_server(id1, ServerOpts::default(), |tls| {
        upgrade(tls);
        tls.write_all(&[0x88, 0]).unwrap();
        assert!(request(tls, 8).is_empty());
    });
    let (second, b) = spawn_server(id2, ServerOpts::default(), resumed);
    let task = thread::spawn(move || {
        forward(&listener, first);
        forward(&listener, second);
        a.join().unwrap();
        b.join().unwrap();
    });
    (ep.with_roots(vec![ca1, ca2]), task)
}

fn resumed(tls: &mut ServerTls) {
    upgrade(tls);
    text(tls, r#"["NOTICE","back"]"#);
    assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
}

#[test]
fn reconnect_gets_a_fresh_sender_and_session() {
    let (ep, peer) = two_sessions();
    let start = Instant::now();
    let mut pool = Pool::start(vec![ep], move || start.elapsed(), lower).unwrap();
    let Update::Connected(old) = next(&mut pool, 0) else {
        panic!("first link")
    };
    assert!(matches!(
        next(&mut pool, 0),
        Update::Retry {
            error: Error::Closed,
            ..
        }
    ));
    assert!(matches!(next(&mut pool, 0), Update::Connected(_)));
    assert!(start.elapsed() >= Duration::from_millis(125));
    assert_eq!(old.send(Client::Close("old"), WAIT), Err(Error::Closed));
    assert!(matches!(
        next(&mut pool, 0),
        Update::Reply(Relay::Notice(_))
    ));
    pool.stop().unwrap();
    peer.join().unwrap();
}
