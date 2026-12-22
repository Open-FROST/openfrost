//! End-to-end loopback TCP and TOFU `ofw-tls` Electrum client integration tests.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod common;
#[path = "common/stalled_peer_tests.rs"]
mod stalled_peer_tests;

#[forbid(unsafe_code)]
mod suite {
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::common;
    use common::electrum_server::{
        serve_electrum, serve_trickle_after_version, BLOCK_170_TX1, PUSH_STATUS_HEX,
    };
    use ofw_electrum::{
        verify_merkle_root, ElectrumClient, ElectrumError, ElectrumLimits, ElectrumStream,
        ElectrumTimeouts, Notification, ScriptHash, StatusHash, Txid,
    };

    /// Exercises the full Electrum v1.4 RPC suite, SPV proof verification and push notifications.
    fn run_full_electrum_flow(client: &mut ElectrumClient<ElectrumStream>) {
        let sh = ScriptHash::from_script(&[0x51, 0x20, 0x09]);
        let tip = client.subscribe_headers().unwrap();
        assert_eq!(tip.height, 170);
        assert_eq!(client.subscribe_scripthash(sh).unwrap(), None);
        let expected_status = StatusHash::from_hex(PUSH_STATUS_HEX).unwrap();
        let pushed = client
            .poll_notification(Duration::from_secs(2))
            .unwrap()
            .expect("scripthash push notification");
        assert_eq!(
            pushed,
            Notification::ScriptHash {
                scripthash: sh,
                status: Some(expected_status),
            }
        );
        verify_queries_and_spv(client, sh, &tip.header);
        let _ = client.shutdown();
    }

    fn verify_queries_and_spv(
        client: &mut ElectrumClient<ElectrumStream>,
        sh: ScriptHash,
        tip_header: &[u8; 80],
    ) {
        let tx1 = Txid::from_hex(BLOCK_170_TX1).unwrap();
        let history = client.get_history(sh).unwrap();
        assert_eq!(
            (history.len(), history[0].height, history[1].height),
            (2, 170, -1)
        );
        let utxos = client.list_unspent(sh).unwrap();
        assert_eq!((utxos.len(), utxos[0].value_sats), (1, 1_000_000_000));
        assert_eq!(client.get_balance(sh).unwrap().unconfirmed_sats, -5_000);
        assert_eq!(
            client.get_transaction(tx1).unwrap(),
            vec![0x01, 0x00, 0x00, 0x00, 0xde, 0xad, 0xbe, 0xef]
        );
        let proof = client.get_merkle(tx1, 170).unwrap();
        verify_merkle_root(&tx1, &proof, tip_header).unwrap();
        assert_eq!(client.estimate_fee(6).unwrap(), Some(1_000));
        assert_eq!(client.broadcast(&[0x01, 0x00], Some(tx1)).unwrap(), tx1);
    }

    #[test]
    fn plain_tcp_end_to_end_electrum_flow() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        let server_count = Arc::clone(&count);
        let handle = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            serve_electrum(tcp, server_count);
        });
        let timeouts = ElectrumTimeouts {
            connect: Duration::from_secs(2),
            request: Duration::from_secs(2),
        };
        let mut client =
            ElectrumClient::connect_plain(addr, timeouts, ElectrumLimits::default()).unwrap();
        assert!(!client.stream().unwrap().is_tls());
        run_full_electrum_flow(&mut client);
        handle.join().unwrap();
        assert!(count.load(Ordering::SeqCst) >= 9);
    }

    #[test]
    fn plain_tcp_slow_loris_trickle_hits_request_deadline() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            serve_trickle_after_version(tcp, Duration::from_millis(35), 25);
        });
        let timeouts = ElectrumTimeouts {
            connect: Duration::from_secs(2),
            request: Duration::from_millis(180),
        };
        let mut client =
            ElectrumClient::connect_plain(addr, timeouts, ElectrumLimits::default()).unwrap();
        let start = Instant::now();
        assert!(matches!(client.ping(), Err(ElectrumError::TimedOut)));
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(client.is_closed());
        handle.join().unwrap();
    }

    #[cfg(target_os = "macos")]
    mod macos_tls_tests {
        use super::*;
        use common::cert_gen::{make_electrum_self_signed, now_unix};
        use common::electrum_server::serve_stall_after_version;
        use common::keys::{SERVER_KEY_A, SERVER_KEY_B};
        use common::tls_server::spawn_tls_server;
        use ofw_electrum::{ElectrumEndpoint, ElectrumTlsPolicy, ElectrumTransport};
        use ofw_tls::{
            CertPin, MemoryPinStore, PinKind, PinStore, PinTarget, ServerName, TlsError,
            TofuOutcome,
        };

        fn endpoint_for(addr: std::net::SocketAddr, port: u16) -> ElectrumEndpoint {
            ElectrumEndpoint {
                addr,
                server_name: ServerName::parse("electrum.local").unwrap(),
                port,
            }
        }

        fn connect_tofu(
            ep: &ElectrumEndpoint,
            store: &mut MemoryPinStore,
            now: u64,
            timeouts: ElectrumTimeouts,
        ) -> Result<ElectrumClient<ElectrumStream>, ElectrumError> {
            let transport = ElectrumTransport::Tls {
                policy: ElectrumTlsPolicy::Tofu {
                    kind: PinKind::SpkiSha256,
                    store,
                },
                verify_time_unix: Some(now),
            };
            ElectrumClient::connect(ep, transport, timeouts, ElectrumLimits::default())
        }

        fn spawn_electrum_tls(
            key: &[u8; 97],
            serial: u8,
            now: u64,
            conns: usize,
        ) -> (
            std::net::SocketAddr,
            Arc<AtomicUsize>,
            thread::JoinHandle<()>,
        ) {
            let id = make_electrum_self_signed(key, serial, now);
            let rpcs = Arc::new(AtomicUsize::new(0));
            let count = Arc::clone(&rpcs);
            let (addr, handle) = spawn_tls_server(id, conns, move |tls| {
                serve_electrum(tls, Arc::clone(&count));
            });
            (addr, rpcs, handle)
        }

        fn ping_and_close(mut client: ElectrumClient<ElectrumStream>) -> TofuOutcome {
            assert!(client.stream().unwrap().is_tls());
            let outcome = client.stream().unwrap().tofu_outcome();
            client.ping().unwrap();
            let _ = client.shutdown();
            outcome
        }

        #[test]
        fn tls_tofu_pins_matches_and_rejects_rotated_key_before_version() {
            let now = now_unix();
            let (addr_a, _rpcs_a, h_a) = spawn_electrum_tls(&SERVER_KEY_A, 1, now, 2);
            let (addr_b, rpcs_b, h_b) = spawn_electrum_tls(&SERVER_KEY_B, 2, now, 1);
            let timeouts = ElectrumTimeouts {
                connect: Duration::from_secs(3),
                request: Duration::from_secs(3),
            };
            let mut store = MemoryPinStore::new();
            let ep_a = endpoint_for(addr_a, 50002);
            let TofuOutcome::PinnedFirstUse(pin_a) =
                ping_and_close(connect_tofu(&ep_a, &mut store, now, timeouts).unwrap())
            else {
                panic!("expected PinnedFirstUse on first connect");
            };
            let second_out =
                ping_and_close(connect_tofu(&ep_a, &mut store, now, timeouts).unwrap());
            assert_eq!(second_out, TofuOutcome::Matched(pin_a));
            let err =
                connect_tofu(&endpoint_for(addr_b, 50002), &mut store, now, timeouts).unwrap_err();
            assert!(matches!(
                err,
                ElectrumError::Tls(TlsError::PinMismatch { expected, .. }) if expected == pin_a
            ));
            h_a.join().unwrap();
            h_b.join().unwrap();
            assert_eq!(rpcs_b.load(Ordering::SeqCst), 0);
            let target = PinTarget::new(ep_a.server_name, 50002);
            assert_eq!(store.get_pin(&target).unwrap(), Some(pin_a));
        }

        #[test]
        fn tls_end_to_end_electrum_flow_with_spv_and_push() {
            let now = now_unix();
            let id = make_electrum_self_signed(&SERVER_KEY_A, 3, now);
            let rpcs = Arc::new(AtomicUsize::new(0));
            let server_rpcs = Arc::clone(&rpcs);
            let (addr, handle) = spawn_tls_server(id, 1, move |tls| {
                serve_electrum(tls, Arc::clone(&server_rpcs));
            });
            let timeouts = ElectrumTimeouts {
                connect: Duration::from_secs(3),
                request: Duration::from_secs(3),
            };
            let mut store = MemoryPinStore::new();
            let ep = endpoint_for(addr, addr.port());
            let mut client = connect_tofu(&ep, &mut store, now, timeouts).unwrap();
            assert!(matches!(
                client.stream().unwrap().tofu_outcome(),
                TofuOutcome::PinnedFirstUse(CertPin::SpkiSha256(_))
            ));
            run_full_electrum_flow(&mut client);
            handle.join().unwrap();
            assert!(rpcs.load(Ordering::SeqCst) >= 9);
        }

        #[test]
        fn tls_slow_loris_stall_hits_request_deadline() {
            let now = now_unix();
            let id = make_electrum_self_signed(&SERVER_KEY_A, 4, now);
            let (addr, handle) = spawn_tls_server(id, 1, |tls| {
                serve_stall_after_version(tls, Duration::from_millis(600));
            });
            let timeouts = ElectrumTimeouts {
                connect: Duration::from_secs(3),
                request: Duration::from_millis(180),
            };
            let mut store = MemoryPinStore::new();
            let ep = endpoint_for(addr, addr.port());
            let mut client = connect_tofu(&ep, &mut store, now, timeouts).unwrap();
            let start = Instant::now();
            assert!(matches!(client.ping(), Err(ElectrumError::TimedOut)));
            assert!(start.elapsed() < Duration::from_secs(1));
            assert!(client.is_closed());
            handle.join().unwrap();
        }
    }
}

fn run_stalled_peer_case(bytes: &[u8], delay_ms: u64) -> common::pin_store::StalledPeerOutcome {
    use std::io::Write;
    use std::net::TcpStream;
    use std::time::Duration;

    let (addr, done_tx, handle) = common::pin_store::spawn_stalled_tls_peer();
    let mut tcp = TcpStream::connect(addr).unwrap();
    if delay_ms > 0 {
        std::thread::sleep(Duration::from_millis(delay_ms));
    }
    if !bytes.is_empty() {
        tcp.write_all(bytes).unwrap();
    }
    let _ = done_tx.send(());
    drop(tcp);
    let outcome = handle.join().unwrap();
    drop(done_tx);
    outcome
}

#[test]
fn stalled_tls_peer_distinguishes_hello_empty_and_unexpected_byte() {
    use common::pin_store::StalledPeerOutcome;

    assert_eq!(
        run_stalled_peer_case(&[0x16], 0),
        StalledPeerOutcome::ClientHello
    );
    assert_eq!(run_stalled_peer_case(&[], 0), StalledPeerOutcome::NoBytes);
    let wrong = run_stalled_peer_case(&[0x7b], 0);
    assert_eq!(wrong, StalledPeerOutcome::UnexpectedByte(0x7b));
    assert!(std::panic::catch_unwind(|| wrong.is_client_hello()).is_err());
    assert_eq!(
        run_stalled_peer_case(&[0x7b], 5_500),
        StalledPeerOutcome::UnexpectedByte(0x7b)
    );
}
