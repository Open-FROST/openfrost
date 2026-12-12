//! These tests check server name validation and error payload sanitization.

#![forbid(unsafe_code)]

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

use ofw_tls::{ServerName, TlsError};

#[test]
fn parses_and_canonicalizes_dns_names() {
    let name = ServerName::parse("Fulcrum.Example.COM").expect("valid DNS name");
    assert!(!name.is_ip());
    assert_eq!(name.ip(), None);
    assert_eq!(name.dns(), Some("fulcrum.example.com"));
    assert_eq!(name.sni_hostname(), Some("fulcrum.example.com"));
    assert_eq!(name.verify_name(), "fulcrum.example.com");
    assert_eq!(name.to_string(), "fulcrum.example.com");

    let lower = ServerName::from_str("fulcrum.example.com").expect("valid lowercase DNS");
    assert_eq!(name, lower);

    let single = ServerName::parse("LOCALHOST").expect("single-label hostname");
    assert_eq!(single.sni_hostname(), Some("localhost"));
    assert_eq!(single.verify_name(), "localhost");
}

#[test]
fn parses_ipv4_and_ipv6_literals_without_sni() {
    let v4 = ServerName::parse("127.0.0.1").expect("valid IPv4 literal");
    assert!(v4.is_ip());
    assert_eq!(v4.ip(), Some(IpAddr::V4(Ipv4Addr::LOCALHOST)));
    assert_eq!(v4.dns(), None);
    assert_eq!(v4.sni_hostname(), None);
    assert_eq!(v4.verify_name(), "127.0.0.1");

    let bare_v6 = ServerName::parse("::1").expect("bare IPv6 literal");
    let bracket_v6 = ServerName::parse("[::1]").expect("bracketed IPv6 literal");
    let expanded_v6 = ServerName::parse("[0:0:0:0:0:0:0:1]").expect("expanded IPv6 literal");
    assert_eq!(bare_v6, bracket_v6);
    assert_eq!(bare_v6, expanded_v6);
    assert_eq!(bare_v6.ip(), Some(IpAddr::V6(Ipv6Addr::LOCALHOST)));
    assert_eq!(bare_v6.sni_hostname(), None);
    assert_eq!(bare_v6.verify_name(), "::1");
}

#[test]
fn accepts_maximum_dns_label_and_name_lengths() {
    let label_63 = "a".repeat(63);
    assert_eq!(
        ServerName::parse(&label_63).unwrap().sni_hostname(),
        Some(label_63.as_str())
    );
    assert!(matches!(
        ServerName::parse(&"a".repeat(64)),
        Err(TlsError::InvalidServerName)
    ));

    let prefix = format!("{}.{}.{}.", "a".repeat(63), "b".repeat(63), "c".repeat(63));
    let exact_253 = format!("{prefix}{}", "d".repeat(61));
    let over_254 = format!("{prefix}{}", "d".repeat(62));
    assert_eq!(exact_253.len(), 253);
    assert_eq!(over_254.len(), 254);
    assert!(ServerName::parse(&exact_253).is_ok());
    assert!(matches!(
        ServerName::parse(&over_254),
        Err(TlsError::InvalidServerName)
    ));
}

const BAD_NAMES: &[&str] = &[
    "",
    ".",
    "example.com.",
    ".example.com",
    "a..b.example.com",
    "-bad.example.com",
    "bad-.example.com",
    "example.com:443",
    "127.0.0.1:50002",
    "[::1]:443",
    "[127.0.0.1]",
    "[::1",
    "::1]",
    "fe80::1%en0",
    "0177.0.0.1",
    "127.0.0.01",
    "127.0.0.999",
    "1.2.3.4.5",
    "127.1",
    "2130706433",
    "0x7f.0.0.1",
    "0x7f000001",
    "host.123",
    "user@example.com",
    "example.com/path",
    "example.com?query",
    "example.com#frag",
    "example.com\0",
    "example.com\r\n",
    "example com",
    "bad_label.example.com",
    "exämple.com",
];

#[test]
fn rejects_malformed_hostnames_ports_and_numeric_ips() {
    for raw in BAD_NAMES {
        assert!(
            matches!(ServerName::parse(raw), Err(TlsError::InvalidServerName)),
            "expected {raw:?} to fail validation"
        );
    }
}

#[test]
fn io_error_conversion_drops_custom_payload() {
    let custom = io::Error::new(io::ErrorKind::BrokenPipe, "secret-token-leak");
    let err = TlsError::from(custom);
    let shown = format!("{err} | {err:?}");
    assert!(!shown.contains("secret-token-leak"));
    assert!(matches!(
        err,
        TlsError::Io(ref inner) if inner.kind() == io::ErrorKind::BrokenPipe
    ));

    let os_err = io::Error::from_raw_os_error(libc_econnreset());
    let wrapped = TlsError::from(os_err);
    assert!(matches!(
        wrapped,
        TlsError::Io(ref inner) if inner.raw_os_error() == Some(libc_econnreset())
    ));
}

/// Returns a portable non-zero OS error code for testing `raw_os_error` preservation.
fn libc_econnreset() -> i32 {
    io::Error::from_raw_os_error(54)
        .raw_os_error()
        .unwrap_or(54)
}

#[cfg(target_os = "macos")]
#[test]
fn unrepresentable_connect_timeout_returns_invalid_input() {
    let cfg = ofw_tls::TlsConfig::new(
        ServerName::parse("localhost").unwrap(),
        ofw_tls::TrustPolicy::SystemRoots,
    );
    let timeouts = ofw_tls::Timeouts {
        connect: std::time::Duration::MAX,
        ..ofw_tls::Timeouts::default()
    };
    let err = ofw_tls::connect_tcp("127.0.0.1:9".parse().unwrap(), timeouts, cfg).unwrap_err();
    assert!(matches!(&err, TlsError::Io(e) if e.kind() == io::ErrorKind::InvalidInput));
}
