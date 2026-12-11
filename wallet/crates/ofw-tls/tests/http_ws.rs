//! End-to-end `ofw-http` Basic-Auth wipe and `ofw-ws` loopback tests over `TlsStream<TcpStream>`.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod common;

use common::cert_gen::{make_ca_and_localhost_server, now_unix};
use common::server::{spawn_server, ServerOpts, ServerTls};
use ofw_http::{exchange, Limits as HttpLimits, Request};
use ofw_secret::Secret;
use ofw_tls::{connect_tcp, ServerName, Timeouts, TlsConfig, TrustPolicy};
use ofw_ws::{accept_key, connect as ws_connect, Limits as WsLimits, Message};

fn ca_localhost() -> (Vec<u8>, common::cert_gen::ServerIdentity) {
    let now = now_unix();
    make_ca_and_localhost_server(now - 86_400, now + 300 * 86_400)
}

fn read_until_head_end(tls: &mut ServerTls) -> Vec<u8> {
    let mut data = Vec::new();
    let mut buf = [0u8; 256];
    while !data.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = tls.read_some(&mut buf).expect("read head");
        assert!(n > 0, "unexpected EOF before head end");
        data.extend_from_slice(&buf[..n]);
    }
    data
}

fn read_exact_tls(tls: &mut ServerTls, out: &mut [u8]) {
    let mut pos = 0;
    while pos < out.len() {
        let n = tls.read_some(&mut out[pos..]).expect("read frame bytes");
        assert!(n > 0, "unexpected EOF reading frame");
        pos += n;
    }
}

fn read_masked_ws_frame(tls: &mut ServerTls) -> (u8, Vec<u8>) {
    let mut head = [0u8; 2];
    read_exact_tls(tls, &mut head);
    assert_eq!(head[0] & 0x80, 0x80, "FIN bit must be set");
    assert_eq!(head[1] & 0x80, 0x80, "client frame must be masked");
    let len = usize::from(head[1] & 0x7F);
    assert!(len < 126, "small test frame");
    let mut mask = [0u8; 4];
    read_exact_tls(tls, &mut mask);
    let mut payload = vec![0u8; len];
    read_exact_tls(tls, &mut payload);
    for (idx, byte) in payload.iter_mut().enumerate() {
        *byte ^= mask[idx % 4];
    }
    (head[0] & 0x0F, payload)
}

fn send_unmasked_ws_frame(tls: &mut ServerTls, opcode: u8, payload: &[u8]) {
    assert!(payload.len() < 126);
    let mut frame = Vec::with_capacity(2 + payload.len());
    frame.push(0x80 | opcode);
    frame.push(payload.len() as u8);
    frame.extend_from_slice(payload);
    tls.write_all(&frame).expect("send server ws frame");
}

fn upgrade_ws_server(tls: &mut ServerTls) {
    let head = read_until_head_end(tls);
    let head_str = std::str::from_utf8(&head).expect("UTF-8 upgrade head");
    let key = head_str
        .lines()
        .find_map(|line| line.strip_prefix("Sec-WebSocket-Key: "))
        .expect("Sec-WebSocket-Key header");
    let accept = accept_key(key.trim());
    let resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    tls.write_all(resp.as_bytes()).expect("write 101");
}

fn run_ws_echo_server(tls: &mut ServerTls) {
    upgrade_ws_server(tls);
    send_unmasked_ws_frame(tls, 0x9, b"ping");
    assert_eq!(read_masked_ws_frame(tls), (0xA, b"ping".to_vec()));
    send_unmasked_ws_frame(tls, 0x1, b"hello-over-tls");
    assert_eq!(
        read_masked_ws_frame(tls),
        (0x1, b"client-over-tls".to_vec())
    );
    assert_eq!(
        read_masked_ws_frame(tls),
        (0x8, 1000u16.to_be_bytes().to_vec())
    );
    send_unmasked_ws_frame(tls, 0x8, &1000u16.to_be_bytes());
    tls.close_notify();
}

fn serve_authed_http(tls: &mut ServerTls) {
    let mut req = read_until_head_end(tls);
    let head_end = req.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    if req.len() < head_end + 8 {
        let mut tail = vec![0u8; head_end + 8 - req.len()];
        read_exact_tls(tls, &mut tail);
        req.extend_from_slice(&tail);
    }
    let text = std::str::from_utf8(&req).unwrap();
    assert!(text.contains("Authorization: Basic X19jb29raWVfXzp0b3Atc2VjcmV0LXBhc3M=\r\n"));
    tls.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\n{\"ok\":1}")
        .unwrap();
    tls.close_notify();
}

#[test]
fn ofw_http_basic_auth_over_tls_wipes_secret_and_hides_credentials() {
    let (ca, id) = ca_localhost();
    let (addr, srv) = spawn_server(id, ServerOpts::default(), serve_authed_http);
    let mut password = Secret::from_bytes(b"top-secret-pass");
    let pass_hook = password.record_on_drop();
    let mut req = Request::new("POST", "localhost", "/rpc");
    req.body = br#"{"id":1}"#.to_vec();
    req.basic_auth(b"__cookie__", password.as_bytes()).unwrap();
    drop(password);

    let roots = [ca];
    let host = ServerName::parse("localhost").unwrap();
    let cfg = TlsConfig::new(host, TrustPolicy::CustomRoots(&roots));
    let mut tls = connect_tcp(addr, Timeouts::default(), cfg).unwrap();
    let resp = exchange(&mut tls, &req, HttpLimits::default()).unwrap();
    assert_eq!(
        (resp.status, resp.body.as_slice()),
        (200, br#"{"ok":1}"#.as_slice())
    );
    let dbg = format!("{tls:?}");
    assert!(!dbg.contains("top-secret-pass") && !dbg.contains("X19jb29raWVf"));
    let snap = pass_hook.lock().unwrap().take().expect("drop hook ran");
    assert_eq!(snap.len, 0);
    assert_eq!(snap.bytes, vec![0; 15]);
    srv.join().unwrap();
}

#[test]
fn ofw_ws_masked_ping_pong_text_and_close_over_tls() {
    let (ca, id) = ca_localhost();
    let (addr, srv) = spawn_server(id, ServerOpts::default(), run_ws_echo_server);
    let roots = [ca];
    let cfg = TlsConfig::new(
        ServerName::parse("localhost").unwrap(),
        TrustPolicy::CustomRoots(&roots),
    );
    let tls = connect_tcp(addr, Timeouts::default(), cfg).unwrap();
    let mut ws = ws_connect(tls, "localhost", "/ws", WsLimits::default()).unwrap();

    assert_eq!(ws.read().unwrap(), Message::Text("hello-over-tls".into()));
    ws.send_text("client-over-tls").unwrap();
    ws.close(1000).unwrap();
    assert_eq!(ws.read().unwrap(), Message::Close(Some(1000)));
    srv.join().unwrap();
}
