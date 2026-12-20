#![forbid(unsafe_code)]
use crate::common::{
    cert_gen::{make_ca_and_localhost_server, now_unix},
    server::{spawn_server, ServerOpts, ServerTls},
};
use ofw_nostr_net::{Endpoint, RelayUrl};
use std::{
    thread::JoinHandle,
    time::{Duration, Instant},
};

const DAY: u64 = 86_400;
pub fn by() -> Instant {
    Instant::now() + Duration::from_secs(3)
}

pub fn serve(handler: impl FnOnce(&mut ServerTls) + Send + 'static) -> (Endpoint, JoinHandle<()>) {
    let now = now_unix();
    let (ca, id) = make_ca_and_localhost_server(now - DAY, now + DAY);
    let (addr, task) = spawn_server(id, ServerOpts::default(), handler);
    let url = RelayUrl::parse(&format!("wss://localhost:{}/relay?k=v", addr.port())).unwrap();
    let ep = url.resolve(addr.ip()).unwrap().with_roots(vec![ca]);
    (ep, task)
}

pub fn exact(tls: &mut ServerTls, mut dst: &mut [u8]) {
    while !dst.is_empty() {
        let n = tls.read_some(dst).unwrap();
        assert_ne!(n, 0);
        dst = &mut dst[n..];
    }
}

pub fn upgrade(tls: &mut ServerTls) {
    let mut data = Vec::new();
    while !data.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        exact(tls, &mut byte);
        data.push(byte[0]);
        assert!(data.len() < 4096);
    }
    let request = std::str::from_utf8(&data).unwrap();
    assert!(request.starts_with("GET /relay?k=v HTTP/1.1\r\nHost: localhost:"));
    let key = request
        .lines()
        .find_map(|line| line.strip_prefix("Sec-WebSocket-Key: "))
        .unwrap();
    let accept = ofw_ws::accept_key(key);
    let head=format!("HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: {accept}\r\n\r\n");
    tls.write_all(head.as_bytes()).unwrap();
}
