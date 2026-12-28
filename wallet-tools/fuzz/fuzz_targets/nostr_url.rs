//! Check the relay address and HTTP target without DNS or network access.
#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_nostr_net::{Error, RelayUrl, MAX_URL_BYTES};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

fn check_address(url: RelayUrl) {
    let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let Some(ip) = url.server_name().ip() else {
        assert!(url.resolve(loopback).is_ok());
        return;
    };
    let other = match ip {
        IpAddr::V4(_) => IpAddr::V6(Ipv6Addr::LOCALHOST),
        IpAddr::V6(_) => loopback,
    };
    assert!(matches!(url.clone().resolve(other), Err(Error::InvalidUrl)));
    assert!(url.resolve(ip).is_ok());
}

fn check(raw: &str) {
    let url = match RelayUrl::parse(raw) {
        Ok(url) => url,
        Err(Error::InvalidUrl) => return,
        Err(error) => panic!("unexpected URL error {error}"),
    };
    assert!(raw.len() <= MAX_URL_BYTES && raw.starts_with("wss://"));
    assert!(raw.bytes().all(|byte| byte.is_ascii_graphic()));
    assert!(!raw.contains('#'));
    assert!(!url.host().is_empty() && !url.host().contains(['@', '/', '?']));
    assert_ne!(url.port(), 0);
    assert!(url.path().starts_with('/'));
    let canonical = format!("wss://{}{}", url.host(), url.path());
    // Adding the default slash or spelling out an IP can lengthen a URL.
    if canonical.len() <= MAX_URL_BYTES {
        let again = RelayUrl::parse(&canonical).unwrap();
        assert_eq!(again.server_name(), url.server_name());
        assert_eq!(again.host(), url.host());
        assert_eq!(again.port(), url.port());
        assert_eq!(again.path(), url.path());
    }
    check_address(url);
}

fuzz_target!(|data: &[u8]| {
    let Ok(raw) = std::str::from_utf8(data) else {
        return;
    };
    check(raw);
    // Exercise the authority and request path even without a scheme in the input.
    if raw.len() <= MAX_URL_BYTES {
        check(&format!("wss://{raw}"));
        check(&format!("wss://relay.example/{raw}"));
    }
});
