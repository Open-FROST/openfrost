//! Offline macOS TLS root-trust, hostname SAN, SNI and protocol hardening tests.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod common;

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use common::cert_gen::{make_ca_and_localhost_server, make_electrum_self_signed, now_unix};
use common::keys::{SERVER_KEY_A, SERVER_KEY_B};
use common::server::{spawn_server, ServerOpts, ServerTls};
use ofw_tls::{
    connect_tcp, MemoryPinStore, PinKind, PinTarget, ServerName, Timeouts, TlsConfig, TlsError,
    TofuOutcome, TrustPolicy,
};

fn echo_once(tls: &mut ServerTls) {
    let mut buf = [0u8; 64];
    if let Ok(n) = tls.read_some(&mut buf) {
        let _ = tls.write_all(&buf[..n]);
    }
    tls.close_notify();
}

fn has_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn custom_roots_accepts_dns_with_sni() {
    let now = now_unix();
    let (ca_der, id) = make_ca_and_localhost_server(now - 86_400, now + 300 * 86_400);
    let wire = Arc::new(Mutex::new(Vec::new()));
    let opts = ServerOpts {
        capture_inbound: Some(wire.clone()),
        ..Default::default()
    };
    let (addr, srv) = spawn_server(id, opts, echo_once);
    let roots = [ca_der];
    let cfg = TlsConfig::new(
        ServerName::parse("localhost").unwrap(),
        TrustPolicy::CustomRoots(&roots),
    );
    let mut client = connect_tcp(addr, Timeouts::default(), cfg).expect("localhost matches SAN");
    client.write_all(b"ping").unwrap();
    let mut reply = Vec::new();
    client.read_to_end(&mut reply).unwrap();
    assert_eq!(reply, b"ping");
    assert_eq!(client.tofu_outcome(), TofuOutcome::NotApplicable);
    srv.join().unwrap();
    assert!(has_bytes(&wire.lock().unwrap(), b"localhost"));
}

#[test]
fn custom_roots_accepts_ip_san_without_sending_sni() {
    let now = now_unix();
    let (ca_der, id) = make_ca_and_localhost_server(now - 86_400, now + 300 * 86_400);
    let wire = Arc::new(Mutex::new(Vec::new()));
    let opts = ServerOpts {
        capture_inbound: Some(wire.clone()),
        ..Default::default()
    };
    let (addr, srv) = spawn_server(id, opts, echo_once);
    let roots = [ca_der];
    let cfg = TlsConfig::new(
        ServerName::parse("127.0.0.1").unwrap(),
        TrustPolicy::CustomRoots(&roots),
    );
    let mut client = connect_tcp(addr, Timeouts::default(), cfg).expect("IP SAN matches");
    client.shutdown().unwrap();
    srv.join().unwrap();
    assert!(!has_bytes(&wire.lock().unwrap(), b"127.0.0.1"));
}

#[test]
fn custom_roots_rejects_wrong_host_and_untrusted_ca() {
    let now = now_unix();
    let (ca_der, id1) = make_ca_and_localhost_server(now - 86_400, now + 300 * 86_400);
    let roots = [ca_der];
    let (a1, s1) = spawn_server(id1, ServerOpts::default(), echo_once);
    let bad = TlsConfig::new(
        ServerName::parse("other.localhost").unwrap(),
        TrustPolicy::CustomRoots(&roots),
    );
    assert!(matches!(
        connect_tcp(a1, Timeouts::default(), bad),
        Err(TlsError::UntrustedCertificate { .. })
    ));
    s1.join().unwrap();

    let (a2, s2) = spawn_server(
        make_electrum_self_signed(&SERVER_KEY_B, 3, now),
        ServerOpts::default(),
        echo_once,
    );
    let wrong = TlsConfig::new(
        ServerName::parse("electrum.local").unwrap(),
        TrustPolicy::CustomRoots(&roots),
    );
    assert!(matches!(
        connect_tcp(a2, Timeouts::default(), wrong),
        Err(TlsError::UntrustedCertificate { .. })
    ));
    s2.join().unwrap();
}

#[test]
fn empty_custom_roots_and_system_roots_reject_self_signed() {
    let now = now_unix();
    let empty: [Vec<u8>; 0] = [];
    let (_, id1) = make_ca_and_localhost_server(now - 86_400, now + 300 * 86_400);
    let (a1, s1) = spawn_server(id1, ServerOpts::default(), echo_once);
    let cfg1 = TlsConfig::new(
        ServerName::parse("localhost").unwrap(),
        TrustPolicy::CustomRoots(&empty),
    );
    assert!(matches!(
        connect_tcp(a1, Timeouts::default(), cfg1),
        Err(TlsError::UntrustedCertificate { .. })
    ));
    s1.join().unwrap();

    let (a2, s2) = spawn_server(
        make_electrum_self_signed(&SERVER_KEY_A, 1, now),
        ServerOpts::default(),
        echo_once,
    );
    let cfg2 = TlsConfig::new(
        ServerName::parse("electrum.local").unwrap(),
        TrustPolicy::SystemRoots,
    );
    assert!(matches!(
        connect_tcp(a2, Timeouts::default(), cfg2),
        Err(TlsError::UntrustedCertificate { .. })
    ));
    s2.join().unwrap();
}

#[test]
fn rejects_tls10_server() {
    let opts = ServerOpts {
        tls10_only: true,
        ..Default::default()
    };
    let (addr, srv) = spawn_server(
        make_electrum_self_signed(&SERVER_KEY_A, 1, now_unix()),
        opts,
        echo_once,
    );
    let mut store = MemoryPinStore::new();
    let server = ServerName::parse("electrum.local").unwrap();
    let target = PinTarget::new(server.clone(), 50002);
    let cfg = TlsConfig::new(
        server,
        TrustPolicy::Tofu {
            target,
            kind: PinKind::LeafSha256,
            store: &mut store,
        },
    );
    assert!(connect_tcp(addr, Timeouts::default(), cfg).is_err());
    srv.join().unwrap();
}

#[test]
fn completes_client_cert_request_without_keychain_and_sends_alpn() {
    let wire = Arc::new(Mutex::new(Vec::new()));
    let opts = ServerOpts {
        request_client_cert: true,
        capture_inbound: Some(wire.clone()),
        ..Default::default()
    };
    let id = make_electrum_self_signed(&SERVER_KEY_A, 1, now_unix());
    let (addr, srv) = spawn_server(id, opts, echo_once);
    let mut store = MemoryPinStore::new();
    let server = ServerName::parse("electrum.local").unwrap();
    let target = PinTarget::new(server.clone(), 50002);
    let trust = TrustPolicy::Tofu {
        target,
        kind: PinKind::SpkiSha256,
        store: &mut store,
    };
    let cfg = TlsConfig::new(server, trust)
        .with_alpn(vec!["h2".into(), "http/1.1".into()])
        .unwrap();
    let mut client = connect_tcp(addr, Timeouts::default(), cfg).expect("handshake succeeds");
    assert_eq!(client.negotiated_alpn(), None);
    client.shutdown().unwrap();
    srv.join().unwrap();
    assert!(has_bytes(
        &wire.lock().unwrap(),
        b"\x00\x10\x00\x0e\x00\x0c\x02h2\x08http/1.1"
    ));
}
