//! These tests check the opening handshake, against RFC 6455 sections 1.3 and 4.

mod peer;

use ofw_ws::{accept_key, connect, Limits, Message, WebSocket, WsError};
use peer::{frame, Peer, FIN, TEXT};

const HOST: &str = "relay.example.com";
const PATH: &str = "/socket?id=1";

/// RFC 6455 section 1.3 gives this key and the accept a server derives from the key.
const RFC_KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";
const RFC_ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

/// This is the key line of a request.
fn key_in(request: &str) -> &str {
    request
        .lines()
        .find_map(|line| line.strip_prefix("Sec-WebSocket-Key: "))
        .expect("the request sends a key")
}

/// This is a server's answer that accepts the request's key, with `extra` header lines.
fn accepting(request: &str, extra: &str) -> Vec<u8> {
    let accept = accept_key(key_in(request));
    format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n{extra}\r\n"
    )
    .into_bytes()
}

/// This is a peer that answers with `head` and a blank line, with the request's accept in place
/// of `{accept}`.
fn answering_with(head: String) -> Peer {
    Peer::answering(move |request| {
        let head = head.replace("{accept}", &accept_key(key_in(request)));
        format!("{head}\r\n").into_bytes()
    })
}

fn connect_to(peer: Peer) -> Result<WebSocket<Peer>, WsError> {
    connect(peer, HOST, PATH, Limits::default())
}

/// This connects to a server that answers with `head`, whatever the request.
fn answered_with(head: &str) -> WsError {
    let head = head.as_bytes().to_vec();
    connect_to(Peer::answering(move |_| head)).expect_err("the handshake must fail")
}

#[test]
fn the_rfc_6455_key_gives_its_accept() {
    assert_eq!(accept_key(RFC_KEY), RFC_ACCEPT);
}

#[test]
fn the_client_sends_the_opening_handshake() {
    let socket = connect_to(Peer::answering(|request| accepting(request, ""))).unwrap();
    let request = String::from_utf8(socket.get_ref().written.clone()).unwrap();
    let key = key_in(&request);
    assert_eq!(
        request,
        format!(
            "GET /socket?id=1 HTTP/1.1\r\nHost: relay.example.com\r\nUpgrade: websocket\r\n\
             Connection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        )
    );
    // The key is 16 random bytes in base64, so it has 24 characters and ends in two pads.
    assert_eq!(key.len(), 24);
    assert!(key.ends_with("=="));
    let alphabet = |c: char| c.is_ascii_alphanumeric() || c == '+' || c == '/';
    assert!(key[..22].chars().all(alphabet), "{key}");
}

#[test]
fn each_connection_sends_a_new_key() {
    let first = connect_to(Peer::answering(|request| accepting(request, ""))).unwrap();
    let second = connect_to(Peer::answering(|request| accepting(request, ""))).unwrap();
    let request = |socket: &WebSocket<Peer>| String::from_utf8(socket.get_ref().written.clone());
    let (first, second) = (request(&first).unwrap(), request(&second).unwrap());
    assert_ne!(key_in(&first), key_in(&second));
}

#[test]
fn a_frame_right_after_the_head_is_kept() {
    let peer =
        Peer::answering(|request| [accepting(request, ""), frame(FIN | TEXT, b"early")].concat());
    let mut socket = connect_to(peer).unwrap();
    assert_eq!(socket.read().unwrap(), Message::Text("early".into()));
}

#[test]
fn connect_keeps_the_limits() {
    let peer = Peer::answering(|request| {
        [accepting(request, ""), frame(FIN | TEXT, b"eleven long")].concat()
    });
    let limits = Limits {
        max_frame: 10,
        max_message: 10,
        ..Limits::default()
    };
    let mut socket = connect(peer, HOST, PATH, limits).unwrap();
    assert!(matches!(socket.read(), Err(WsError::TooLarge)));
}

#[test]
fn header_names_and_tokens_ignore_case() {
    let peer = Peer::answering(|request| {
        let accept = accept_key(key_in(request));
        format!(
            "HTTP/1.1 101 OK\r\nupgrade: WebSocket\r\nCONNECTION: keep-alive, upgrade\r\n\
             sec-websocket-accept:{accept} \r\nServer: test\r\n\r\n"
        )
        .into_bytes()
    });
    assert!(connect_to(peer).is_ok());
}

#[test]
fn bytes_past_ascii_in_a_value_or_reason_are_accepted() {
    // HTTP lets a reason phrase and a header value carry bytes past ASCII (RFC 9110 section 5.5).
    let peer = Peer::answering(|request| {
        let accepted = accepting(request, "X-Label: caf\u{e9}\r\n");
        let headers = &accepted["HTTP/1.1 101 Switching Protocols".len()..];
        [b"HTTP/1.1 101 Caf\xe9".as_slice(), headers].concat()
    });
    assert!(connect_to(peer).is_ok());
}

#[test]
fn a_wrong_accept_fails() {
    let error = answered_with(&format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Accept: {RFC_ACCEPT}\r\n\r\n"
    ));
    assert!(matches!(error, WsError::BadAccept), "{error:?}");
}

#[test]
fn a_missing_accept_fails() {
    let error = answered_with(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n",
    );
    assert!(matches!(error, WsError::BadAccept), "{error:?}");
}

#[test]
fn a_200_status_fails() {
    let error = answered_with("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
    assert!(matches!(error, WsError::Handshake(_)), "{error:?}");
}

/// This is a good response head without its blank line, with `{accept}` in place of the accept.
const GOOD: &str =
    "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
                    Sec-WebSocket-Accept: {accept}\r\n";

#[test]
fn repeated_or_combined_upgrade_values_fail() {
    let heads = [
        format!("{GOOD}Upgrade: websocket\r\n"),
        format!("{GOOD}uPgRaDe: WebSocket\r\n"),
        GOOD.replace("Upgrade: websocket", "Upgrade: websocket, websocket"),
    ];
    for head in heads {
        let error = connect_to(answering_with(head.clone())).expect_err(&head);
        assert!(matches!(error, WsError::Handshake(_)), "{error:?}");
    }
}

#[test]
fn connection_lines_have_the_same_meaning_as_a_token_list() {
    let values = [
        "Connection: keep-alive, Upgrade",
        "Connection: keep-alive\r\nConnection: Upgrade",
        "Connection: Upgrade\r\nconnection: keep-alive",
        "Connection: Upgrade\r\nconnection: Upgrade",
    ];
    for value in values {
        let head = GOOD.replace("Connection: Upgrade", value);
        assert!(connect_to(answering_with(head)).is_ok(), "{value}");
    }
}

#[test]
fn a_response_that_breaks_the_upgrade_fails() {
    let good = GOOD;
    let heads = [
        good.replace("HTTP/1.1", "HTTP/1.0"),
        good.replace("101", "1O1"),
        good.replace("websocket", "h2c"),
        good.replace("Upgrade: websocket\r\n", ""),
        good.replace("Connection: Upgrade", "Connection: keep-alive"),
        format!("{good}Sec-WebSocket-Extensions: permessage-deflate\r\n"),
        format!("{good}Sec-WebSocket-Protocol: chat\r\n"),
        format!("{good}X-Long: a\r\n b\r\n"),
        format!("{good}No colon\r\n"),
        format!("{good}Bad Name: x\r\n"),
        format!("{good}: no name\r\n"),
        format!("{good}X-Nul: a\0b\r\n"),
        format!("{good}X-Delete: \x7f\r\n"),
        format!("{good}Sec-WebSocket-Accept: {{accept}}\r\n"),
        format!("{good}X-Bare: a\nb\r\n"),
    ];
    for head in heads {
        let error = connect_to(answering_with(head.clone())).expect_err(&head);
        assert!(
            matches!(error, WsError::Handshake(_)),
            "{head:?} gave {error:?}"
        );
    }
}

#[test]
fn the_stream_ending_mid_head_fails() {
    let error = answered_with("HTTP/1.1 101 Switching Protocols\r\nUpgrade: web");
    assert!(matches!(error, WsError::UnexpectedEof), "{error:?}");
}

#[test]
fn a_head_of_exactly_64_kib_is_read() {
    let peer = Peer::answering(|request| {
        let head = accepting(request, "X-Pad: \r\n");
        let pad = vec![b'a'; 64 * 1024 - head.len()];
        let at = head.len() - "\r\n\r\n".len();
        [&head[..at], &pad, &head[at..]].concat()
    });
    assert!(connect_to(peer).is_ok());
}

#[test]
fn a_head_over_64_kib_fails() {
    let head = format!(
        "HTTP/1.1 101 Switching Protocols\r\nX-Pad: {}",
        "a".repeat(70 * 1024)
    );
    let error = answered_with(&head);
    assert!(matches!(error, WsError::Handshake(_)), "{error:?}");
}

#[test]
fn a_host_or_path_that_could_split_the_request_fails() {
    let targets = [
        ("relay.example.com\r\nX-Injected: 1", PATH),
        ("", PATH),
        (HOST, "/a b"),
        (HOST, "no-slash"),
        (HOST, "/\u{e9}"),
    ];
    for (host, path) in targets {
        let peer = Peer::serving(Vec::new());
        let error = connect(peer, host, path, Limits::default()).expect_err(path);
        assert!(
            matches!(error, WsError::Handshake(_)),
            "{host:?} {path:?} gave {error:?}"
        );
    }
}
