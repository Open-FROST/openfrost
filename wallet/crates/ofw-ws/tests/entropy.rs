#![forbid(unsafe_code)]

mod peer;

use ofw_ws::{connect_with_random, Limits, WebSocket, WsError};
use peer::{Peer, CLOSE, FIN, NORMAL, PING};
use std::io;

fn fail(_: &mut [u8]) -> io::Result<()> {
    Err(io::ErrorKind::TimedOut.into())
}

#[test]
fn failed_nonce_draw_writes_no_upgrade_and_is_distinct_from_io() {
    let mut peer = Peer::serving(Vec::new());
    let result = connect_with_random(&mut peer, "example.com", "/", Limits::default(), fail);
    assert!(matches!(result, Err(WsError::Entropy)));
    assert!(peer.written.is_empty());
}

#[test]
fn failed_mask_draw_ends_the_connection_before_writing_a_frame() {
    for close in [false, true] {
        let mut ws =
            WebSocket::from_upgraded_with_random(Peer::serving(vec![]), Limits::default(), fail);
        let result = if close {
            ws.close(NORMAL)
        } else {
            ws.send_text("hello")
        };
        assert!(matches!(result, Err(WsError::Entropy)));
        assert!(ws.get_ref().written.is_empty());
        assert!(matches!(ws.read(), Err(WsError::Closed)));
    }
}

#[test]
fn automatic_pongs_and_close_replies_propagate_mask_failure() {
    const RESERVED: u8 = 0x3;
    for opcode in [PING, CLOSE, RESERVED] {
        let peer = Peer::serving(vec![FIN | opcode, 0]);
        let mut ws = WebSocket::from_upgraded_with_random(peer, Limits::default(), fail);
        assert!(matches!(ws.read_step(), Err(WsError::Entropy)));
        assert!(ws.get_ref().written.is_empty());
        assert!(matches!(ws.send_text("late"), Err(WsError::Closed)));
    }
}

#[test]
fn the_handshake_source_also_supplies_the_first_mask() {
    let peer = Peer::answering(|request| {
        let key = request
            .lines()
            .find_map(|line| line.strip_prefix("Sec-WebSocket-Key: "))
            .unwrap();
        let accept = ofw_ws::accept_key(key);
        format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n").into_bytes()
    });
    let mut first = true;
    let mut ws = connect_with_random(peer, "example.com", "/", Limits::default(), |bytes| {
        if !first {
            return fail(bytes);
        }
        first = false;
        bytes.fill(0);
        Ok(())
    })
    .unwrap();
    let sent = ws.get_ref().written.len();
    assert!(matches!(ws.send_text("hello"), Err(WsError::Entropy)));
    assert_eq!(ws.get_ref().written.len(), sent);
}
