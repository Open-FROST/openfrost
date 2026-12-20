//! These tests check request limits on the loopback server.

use std::io::ErrorKind;
use std::time::Duration;

use super::mock_bitcoind::{read_http_post, MockBitcoind};

fn raw_mock_request(addr: std::net::SocketAddr, request: &str) -> String {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    let mut tcp = TcpStream::connect(addr).expect("connect mock");
    tcp.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    tcp.write_all(request.as_bytes()).expect("write request");
    let mut resp = String::new();
    if let Err(error) = tcp.read_to_string(&mut resp) {
        assert_eq!(error.kind(), ErrorKind::ConnectionReset, "{error}");
    }
    resp
}

fn build_header_probe(token: &str, total_headers: usize) -> String {
    let auth = ofw_codec::base64::encode(format!("__cookie__:{token}").as_bytes());
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"getwalletinfo","params":[]}"#;
    let len = body.len();
    let mut req =
        format!("POST / HTTP/1.1\r\nAuthorization: Basic {auth}\r\nContent-Length: {len}\r\n");
    for i in 2..total_headers {
        req.push_str(&format!("X-Pad-{i}: 1\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    req
}

#[test]
fn loopback_mock_enforces_exact_64_header_limit() {
    let token = "mock-bounds-token";
    let server = MockBitcoind::start(&format!("__cookie__:{token}"));
    let ok_63 = raw_mock_request(server.addr, &build_header_probe(token, 63));
    assert!(ok_63.starts_with("HTTP/1.1 200 OK"), "63 headers: {ok_63}");
    let ok_64 = raw_mock_request(server.addr, &build_header_probe(token, 64));
    assert!(ok_64.starts_with("HTTP/1.1 200 OK"), "64 headers: {ok_64}");
    let bad_65 = raw_mock_request(server.addr, &build_header_probe(token, 65));
    assert!(bad_65.is_empty(), "65 headers must be rejected: {bad_65}");
}

#[test]
fn mock_rejects_oversized_body_before_reading() {
    const LIMIT: usize = 1024 * 1024;
    // An empty body distinguishes a rejected length from an attempted read.
    for (len, expected) in [
        (LIMIT, ErrorKind::UnexpectedEof),
        (LIMIT + 1, ErrorKind::InvalidData),
    ] {
        let request = format!("POST / HTTP/1.1\r\nContent-Length: {len}\r\n\r\n");
        let err = read_http_post(request.as_bytes()).unwrap_err();
        assert_eq!(err.kind(), expected, "Content-Length {len}");
    }
}
