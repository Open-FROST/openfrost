//! Offline macOS TOFU pinning, anti-poisoning, SPKI renewal and validity window tests.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod common;

use std::cell::Cell;

use common::cert_gen::{
    import_p256_private_key, make_electrum_self_signed, make_server_identity, now_unix, sign_cert,
    CertSpec, ServerIdentity,
};
use common::keys::{SERVER_KEY_A, SERVER_KEY_B};
use common::server::{spawn_server, ServerOpts, ServerTls, WireFault};
use ofw_tls::{
    connect_tcp, CertPin, MemoryPinStore, PeerCert, PinKind, PinStore, PinTarget, ServerName,
    Timeouts, TlsConfig, TlsError, TofuOutcome, TrustPolicy,
};

struct SpyPinStore {
    inner: MemoryPinStore,
    gets: Cell<usize>,
    records: usize,
}

impl PinStore for SpyPinStore {
    fn get_pin(&self, target: &PinTarget) -> Result<Option<CertPin>, String> {
        self.gets.set(self.gets.get() + 1);
        self.inner.get_pin(target)
    }

    fn record_first_use(&mut self, target: &PinTarget, pin: CertPin) -> Result<(), String> {
        self.records += 1;
        self.inner.record_first_use(target, pin)
    }
}

fn close_cleanly(tls: &mut ServerTls) {
    tls.close_notify();
}

fn tofu_cfg<'a>(host: &str, kind: PinKind, store: &'a mut dyn PinStore) -> TlsConfig<'a> {
    let server = ServerName::parse(host).unwrap();
    let target = PinTarget::new(server.clone(), 50002);
    TlsConfig::new(
        server,
        TrustPolicy::Tofu {
            target,
            kind,
            store,
        },
    )
}

fn connect_tofu(id: ServerIdentity, store: &mut dyn PinStore) -> Result<TofuOutcome, TlsError> {
    let (addr, srv) = spawn_server(id, ServerOpts::default(), close_cleanly);
    let res = connect_tcp(
        addr,
        Timeouts::default(),
        tofu_cfg("electrum.local", PinKind::LeafSha256, store),
    );
    let out = res.map(|mut stream| {
        let outcome = stream.tofu_outcome();
        let _ = stream.shutdown();
        outcome
    });
    srv.join().unwrap();
    out
}

fn timed_self_signed(serial: u8, not_before: u64, not_after: u64) -> ServerIdentity {
    let key = import_p256_private_key(&SERVER_KEY_A);
    let spec = CertSpec {
        serial,
        subject_cn: "time.local",
        issuer_cn: "time.local",
        not_before,
        not_after,
        is_ca: true,
        dns_sans: &["time.local"],
        ipv4_sans: &[],
    };
    make_server_identity(sign_cert(&key, &key, &spec), &key, &[])
}

#[test]
fn tofu_pins_first_use_matches_second_and_rejects_rotated_key() {
    let now = now_unix();
    let key_a = import_p256_private_key(&SERVER_KEY_A);
    let first_id = make_electrum_self_signed(&SERVER_KEY_A, 1, now);
    let same_der = first_id.leaf_der.clone();
    let mut store = MemoryPinStore::new();

    let TofuOutcome::PinnedFirstUse(pin) = connect_tofu(first_id, &mut store).unwrap() else {
        panic!("expected PinnedFirstUse");
    };
    let repeat_id = make_server_identity(same_der, &key_a, &[]);
    assert_eq!(
        connect_tofu(repeat_id, &mut store).unwrap(),
        TofuOutcome::Matched(pin)
    );

    let rotated = make_electrum_self_signed(&SERVER_KEY_B, 2, now);
    let err = connect_tofu(rotated, &mut store).unwrap_err();
    assert!(matches!(err, TlsError::PinMismatch { expected, .. } if expected == pin));
}

#[test]
fn tofu_does_not_poison_store_when_handshake_aborts_before_finished() {
    let opts = ServerOpts {
        fault: WireFault::AbortOnChangeCipherSpec,
        ..Default::default()
    };
    let id = make_electrum_self_signed(&SERVER_KEY_A, 1, now_unix());
    let (addr, srv) = spawn_server(id, opts, close_cleanly);
    let mut store = SpyPinStore {
        inner: MemoryPinStore::new(),
        gets: Cell::new(0),
        records: 0,
    };
    let cfg = tofu_cfg("electrum.local", PinKind::LeafSha256, &mut store);
    assert!(connect_tcp(addr, Timeouts::default(), cfg).is_err());
    srv.join().unwrap();

    let target = PinTarget::new(ServerName::parse("electrum.local").unwrap(), 50002);
    assert_eq!(store.gets.get(), 1);
    assert_eq!(store.records, 0);
    assert_eq!(store.inner.get_pin(&target).unwrap(), None);
}

fn connect_pinned(id: ServerIdentity, pin: CertPin) -> Result<(), TlsError> {
    let (addr, srv) = spawn_server(id, ServerOpts::default(), close_cleanly);
    let cfg = TlsConfig::new(
        ServerName::parse("electrum.local").unwrap(),
        TrustPolicy::Pinned(pin),
    );
    let res = connect_tcp(addr, Timeouts::default(), cfg).map(|mut s| {
        let _ = s.shutdown();
    });
    srv.join().unwrap();
    res
}

#[test]
fn renewed_cert_same_key_fails_leaf_pin_and_passes_spki_pin() {
    let now = now_unix();
    let initial = make_electrum_self_signed(&SERVER_KEY_A, 1, now);
    let parsed = PeerCert::from_der(&initial.leaf_der).unwrap();
    let leaf_pin = CertPin::from_cert(&parsed, PinKind::LeafSha256);
    let spki_pin = CertPin::from_cert(&parsed, PinKind::SpkiSha256);

    let r1 = make_electrum_self_signed(&SERVER_KEY_A, 2, now);
    assert!(matches!(
        connect_pinned(r1, leaf_pin),
        Err(TlsError::PinMismatch { .. })
    ));
    let r2 = make_electrum_self_signed(&SERVER_KEY_A, 2, now);
    assert!(connect_pinned(r2, spki_pin).is_ok());
}

#[test]
fn rejects_expired_cert_under_tofu() {
    let now = now_unix();
    let mut store = MemoryPinStore::new();
    let (addr, srv) = spawn_server(
        timed_self_signed(10, now - 7200, now - 3600),
        ServerOpts::default(),
        close_cleanly,
    );
    let err = connect_tcp(
        addr,
        Timeouts::default(),
        tofu_cfg("time.local", PinKind::LeafSha256, &mut store),
    )
    .unwrap_err();
    assert!(matches!(err, TlsError::CertificateExpired { .. }));
    srv.join().unwrap();
}

#[test]
fn rejects_not_yet_valid_cert_under_tofu() {
    let now = now_unix();
    let mut store = MemoryPinStore::new();
    let (addr, srv) = spawn_server(
        timed_self_signed(11, now + 3600, now + 7200),
        ServerOpts::default(),
        close_cleanly,
    );
    let err = connect_tcp(
        addr,
        Timeouts::default(),
        tofu_cfg("time.local", PinKind::LeafSha256, &mut store),
    )
    .unwrap_err();
    assert!(matches!(err, TlsError::CertificateNotYetValid { .. }));
    srv.join().unwrap();
}
