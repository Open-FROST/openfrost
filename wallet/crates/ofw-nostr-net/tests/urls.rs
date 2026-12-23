#![forbid(unsafe_code)]

use ofw_nostr_net::{Error, RelayUrl};

#[test]
fn targets_keep_the_explicit_port_and_query() {
    for (url, host, port, path) in [
        ("wss://Relay.Example", "relay.example", 443, "/"),
        ("wss://localhost:443?s=1", "localhost:443", 443, "/?s=1"),
        (
            "wss://[::1]:9001/a%20b?i=x",
            "[::1]:9001",
            9001,
            "/a%20b?i=x",
        ),
        ("wss://127.0.0.1:88/", "127.0.0.1:88", 88, "/"),
    ] {
        let parsed = RelayUrl::parse(url).unwrap();
        assert_eq!(
            (parsed.host(), parsed.port(), parsed.path()),
            (host, port, path)
        );
    }
}

const INVALID: &[&str] = &[
    "ws://localhost",
    "wss://",
    "wss://a#fragment",
    "wss://a/x#y",
    "wss://user@host",
    "wss://a:b@c",
    "wss://a:0",
    "wss://a:65536",
    "wss://a:+1",
    "wss://a:",
    "wss://a/\r\nHost: b",
    "wss://a/ b",
    "wss://a/\\b",
    "wss://a/%",
    "wss://a/%aa%0x",
    "wss://a/é",
    "wss://a/<>",
    "wss://::1",
    "wss://[::1]x",
    "wss://[a]",
    "wss://127.1",
];
#[test]
fn invalid_or_ambiguous_targets_fail_before_io() {
    for url in INVALID {
        assert!(
            matches!(RelayUrl::parse(url), Err(Error::InvalidUrl)),
            "{url}"
        );
    }
    let huge = format!("wss://a/{}", "x".repeat(4096));
    assert!(RelayUrl::parse(&huge).is_err());
}

#[test]
fn a_literal_cannot_change_address_during_resolution() {
    let url = RelayUrl::parse("wss://[::1]").unwrap();
    assert!(url.resolve("127.0.0.1".parse().unwrap()).is_err());
}

#[test]
fn relay_clones_share_the_request_target() {
    let url = RelayUrl::parse("wss://relay.example/stream?region=west").unwrap();
    let copy = url.clone();
    assert!(std::ptr::eq(url.path(), copy.path()));
    drop(url);
    assert_eq!(copy.path(), "/stream?region=west");
}
