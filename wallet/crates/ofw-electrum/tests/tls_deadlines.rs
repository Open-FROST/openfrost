//! Loopback TLS tests covering idle poll continuity, shutdown close_notify and handshake timeouts.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod common;

#[test]
#[forbid(unsafe_code)]
fn deadline_tcp_subsecond_read_timeout_honors_fraction() {
    use std::io::{self, Read};
    use std::net::TcpStream;
    use std::time::{Duration, Instant};

    use common::pin_store::{assert_timeout_window, spawn_silent_tcp_peer};
    use ofw_electrum::{DeadlineTcp, StreamTimeout};

    let (addr, done_tx, handle) = spawn_silent_tcp_peer();
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).unwrap();
    let mut dtcp = DeadlineTcp::new(tcp);
    let budget = Duration::from_millis(300);
    let start = Instant::now();
    dtcp.set_read_timeout(Some(budget)).unwrap();
    let err = dtcp.read(&mut [0u8; 1]).unwrap_err();
    let elapsed = start.elapsed();
    let _ = done_tx.send(());
    assert_eq!(err.kind(), io::ErrorKind::WouldBlock);
    assert_timeout_window(elapsed, budget, Duration::from_secs(5));
    handle.join().unwrap();
}

#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
mod suite {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpStream;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::common::cert_gen::{make_electrum_self_signed, now_unix};
    use super::common::keys::SERVER_KEY_A;
    use super::common::pin_store::{
        assert_socket_timeouts_cleared, assert_timeout_window, connect_tofu, endpoint, sleep_until,
        spawn_stalled_tls_peer, tofu_transport, SlowPinStore,
    };
    use super::common::tls_server::{spawn_tls_server, ServerTls};
    use ofw_electrum::{
        connect_transport, DeadlineTcp, ElectrumClient, ElectrumError, ElectrumLimits,
        ElectrumTimeouts, Notification, ScriptHash, StatusHash,
    };
    use ofw_tls::{MemoryPinStore, PinKind, ServerName, TlsConfig, TofuOutcome, TrustPolicy};

    const TLS_CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
    const LONG_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
    const DEADLINE_SLACK: Duration = Duration::from_millis(200);
    const MAX_PRECONDITION_ATTEMPTS: usize = 5;

    fn serve_idle_and_delayed_push(tls: ServerTls, sh_hex: String, status_hex: String) {
        let mut reader = BufReader::new(tls);
        let mut line = String::new();
        let replies = [
            r#"{"jsonrpc":"2.0","id":1,"result":["Mock","1.4"]}"#.to_owned(),
            r#"{"jsonrpc":"2.0","id":2,"result":null}"#.to_owned(),
            r#"{"jsonrpc":"2.0","id":3,"result":null}"#.to_owned(),
        ];
        for (idx, reply) in replies.iter().enumerate() {
            line.clear();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                return;
            }
            let writer = reader.get_mut();
            let _ = writer.write_all(reply.as_bytes());
            let _ = writer.write_all(b"\n");
            let _ = writer.flush();
            if idx == 1 {
                thread::sleep(Duration::from_millis(40));
                let push = format!(
                    r#"{{"jsonrpc":"2.0","method":"blockchain.scripthash.subscribe","params":["{sh_hex}","{status_hex}"]}}"#
                );
                let _ = writer.write_all(push.as_bytes());
                let _ = writer.write_all(b"\n");
                let _ = writer.flush();
            }
        }
    }

    fn verify_idle_poll_then_push(
        client: &mut ElectrumClient<ofw_electrum::ElectrumStream>,
        sh: ScriptHash,
        st: StatusHash,
    ) {
        let idle = Duration::from_millis(80);
        assert_eq!(client.poll_notification(idle).unwrap(), None);
        assert!(!client.is_closed());
        assert_eq!(client.subscribe_scripthash(sh).unwrap(), None);
        let expected = Notification::ScriptHash {
            scripthash: sh,
            status: Some(st),
        };
        assert_eq!(
            client.poll_notification(Duration::from_secs(2)).unwrap(),
            Some(expected)
        );
        assert_eq!(client.poll_notification(idle).unwrap(), None);
        client.ping().unwrap();
        let _ = client.shutdown();
    }

    #[test]
    fn tls_idle_poll_notification_preserves_session_for_ping_and_push() {
        let now = now_unix();
        let sh = ScriptHash::from_script(&[0x51, 0x20, 0x77]);
        let st = StatusHash::from_bytes([0x99; 32]);
        let (sh_hex, st_hex) = (sh.to_hex(), st.to_hex());
        let id = make_electrum_self_signed(&SERVER_KEY_A, 11, now);
        let (addr, handle) = spawn_tls_server(id, 1, move |tls| {
            serve_idle_and_delayed_push(tls, sh_hex.clone(), st_hex.clone());
        });
        let timeouts = ElectrumTimeouts {
            connect: TLS_CONNECT_TIMEOUT,
            request: Duration::from_secs(5),
        };
        let mut client = connect_tofu(addr, now, timeouts).unwrap();
        verify_idle_poll_then_push(&mut client, sh, st);
        handle.join().unwrap();
    }

    fn serve_expect_clean_close(tls: ServerTls, saw_close_notify: Arc<AtomicBool>) {
        let mut reader = BufReader::new(tls);
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        let writer = reader.get_mut();
        let _ = writer.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":[\"Mock\",\"1.4\"]}\n");
        let _ = writer.flush();
        let mut byte = [0u8; 1];
        if matches!(reader.read(&mut byte), Ok(0)) {
            saw_close_notify.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn tls_shutdown_and_drop_after_idle_past_request_timeout_send_close_notify() {
        let now = now_unix();
        for explicit_shutdown in [true, false] {
            let id = make_electrum_self_signed(&SERVER_KEY_A, 12, now);
            let saw_close = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&saw_close);
            let (addr, handle) = spawn_tls_server(id, 1, move |tls| {
                serve_expect_clean_close(tls, Arc::clone(&flag));
            });
            let timeouts = ElectrumTimeouts {
                connect: TLS_CONNECT_TIMEOUT,
                request: Duration::from_secs(1),
            };
            let mut client = connect_tofu(addr, now, timeouts).unwrap();
            sleep_until(Instant::now() + timeouts.request + DEADLINE_SLACK);
            if explicit_shutdown {
                client.shutdown().unwrap();
            } else {
                drop(client);
            }
            handle.join().unwrap();
            assert!(
                saw_close.load(Ordering::SeqCst),
                "missing close_notify (explicit={explicit_shutdown})"
            );
        }
    }

    /// `tls_handshake_stall_maps_to_electrum_timed_out` and
    /// `slow_pin_lookup_times_out_while_committed_first_use_succeeds` guard against swapping the
    /// connect and request budgets.
    #[test]
    fn connect_transport_clears_connect_deadline_after_tls_handshake() {
        let now = now_unix();
        let id = make_electrum_self_signed(&SERVER_KEY_A, 13, now);
        let (addr, handle) = spawn_tls_server(id, 1, |mut tls| {
            let mut buf = [0u8; 4];
            if tls.read_exact(&mut buf).is_ok() {
                let _ = tls.write_all(&buf);
            }
        });
        let mut store = SlowPinStore::new();
        let timeouts = ElectrumTimeouts {
            connect: TLS_CONNECT_TIMEOUT,
            request: LONG_REQUEST_TIMEOUT,
        };
        let mut stream =
            connect_transport(&endpoint(addr), tofu_transport(&mut store, now), timeouts).unwrap();
        assert_socket_timeouts_cleared(&stream);
        let past_deadline = store.last_get_at().unwrap() + timeouts.connect + DEADLINE_SLACK;
        sleep_until(past_deadline);
        stream.write_all(b"ping").unwrap();
        let mut reply = [0u8; 4];
        stream.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b"ping");
        handle.join().unwrap();
    }

    fn run_tls_handshake_stall_trial() -> bool {
        let (addr, done_tx, handle) = spawn_stalled_tls_peer();
        let timeouts = ElectrumTimeouts {
            connect: Duration::from_millis(900),
            request: LONG_REQUEST_TIMEOUT,
        };
        let start = Instant::now();
        let res = connect_tofu(addr, now_unix(), timeouts);
        let elapsed = start.elapsed();
        let err = res.err();
        drop(done_tx);
        let outcome = handle.join().unwrap();
        let err = err.expect("stalled TLS handshake must fail");
        assert!(matches!(err, ElectrumError::TimedOut), "got {err:?}");
        assert!(elapsed >= timeouts.connect, "early {elapsed:?}");
        if !outcome.is_client_hello() {
            return false;
        }
        assert_timeout_window(elapsed, timeouts.connect, Duration::from_millis(2500));
        true
    }

    #[test]
    fn tls_handshake_stall_maps_to_electrum_timed_out() {
        for _ in 0..MAX_PRECONDITION_ATTEMPTS {
            if run_tls_handshake_stall_trial() {
                return;
            }
        }
        panic!(
            "precondition failed: peer never saw TLS ClientHello in {MAX_PRECONDITION_ATTEMPTS} attempts"
        );
    }

    #[test]
    fn tls_stream_over_deadline_tcp_works_with_from_stream() {
        let now = now_unix();
        let id = make_electrum_self_signed(&SERVER_KEY_A, 14, now);
        let (addr, handle) = spawn_tls_server(id, 1, |tls| {
            let mut reader = BufReader::new(tls);
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) > 0 {
                let _ = reader
                    .get_mut()
                    .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":[\"Mock\",\"1.4\"]}\n");
            }
        });
        let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).unwrap();
        let mut store = MemoryPinStore::new();
        let name = ServerName::parse("electrum.local").unwrap();
        let target = ofw_tls::PinTarget::new(name.clone(), addr.port());
        let trust = TrustPolicy::Tofu {
            target,
            kind: PinKind::SpkiSha256,
            store: &mut store,
        };
        let cfg = TlsConfig::new(name, trust).with_verify_time(now);
        let tls = ofw_tls::connect(DeadlineTcp::new(tcp), cfg).unwrap();
        let client =
            ElectrumClient::from_stream(tls, Duration::from_secs(2), ElectrumLimits::default())
                .unwrap();
        assert_eq!(client.server_version(), ("Mock", "1.4"));
        handle.join().unwrap();
    }

    #[test]
    fn slow_pin_lookup_times_out_while_committed_first_use_succeeds() {
        let now = now_unix();
        let id = make_electrum_self_signed(&SERVER_KEY_A, 15, now);
        let (addr, handle) = spawn_tls_server(id, 2, |mut tls| {
            let _ = tls.read(&mut [0u8; 1]);
        });
        let timeouts = ElectrumTimeouts {
            connect: TLS_CONNECT_TIMEOUT,
            request: LONG_REQUEST_TIMEOUT,
        };
        let mut store = SlowPinStore::new();
        store.set_record_past_get(Some(timeouts.connect + DEADLINE_SLACK));
        let s1 =
            connect_transport(&endpoint(addr), tofu_transport(&mut store, now), timeouts).unwrap();
        assert!(matches!(s1.tofu_outcome(), TofuOutcome::PinnedFirstUse(_)));
        assert_eq!((store.get_calls(), store.record_calls()), (1, 1));
        assert!(store.last_get_at().unwrap().elapsed() >= timeouts.connect);
        drop(s1);
        store.set_record_past_get(None);
        store.set_get_delay(timeouts.connect + DEADLINE_SLACK);
        let lookup_start = Instant::now();
        let err = connect_transport(&endpoint(addr), tofu_transport(&mut store, now), timeouts)
            .unwrap_err();
        let lookup_elapsed = lookup_start.elapsed();
        assert!(matches!(err, ElectrumError::TimedOut), "got {err:?}");
        assert_eq!((store.get_calls(), store.record_calls()), (2, 1));
        assert_timeout_window(lookup_elapsed, timeouts.connect, Duration::from_secs(10));
        handle.join().unwrap();
    }
}
