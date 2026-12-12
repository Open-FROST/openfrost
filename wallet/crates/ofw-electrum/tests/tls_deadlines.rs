//! Loopback TLS tests covering idle poll continuity, shutdown close_notify and handshake timeouts.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod common;

#[cfg(target_os = "macos")]
#[forbid(unsafe_code)]
mod suite {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::common::cert_gen::{make_electrum_self_signed, now_unix};
    use super::common::keys::SERVER_KEY_A;
    use super::common::tls_server::{spawn_tls_server, ServerTls};
    use ofw_electrum::{
        connect_transport, DeadlineTcp, ElectrumClient, ElectrumEndpoint, ElectrumError,
        ElectrumLimits, ElectrumTimeouts, ElectrumTlsPolicy, ElectrumTransport, Notification,
        ScriptHash, StatusHash,
    };
    use ofw_tls::{
        CertPin, MemoryPinStore, PinKind, PinStore, PinTarget, ServerName, TlsConfig, TrustPolicy,
    };

    fn endpoint(addr: SocketAddr) -> ElectrumEndpoint {
        ElectrumEndpoint {
            addr,
            server_name: ServerName::parse("electrum.local").unwrap(),
            port: addr.port(),
        }
    }

    fn tofu_transport(store: &mut dyn PinStore, now: u64) -> ElectrumTransport<'_> {
        ElectrumTransport::Tls {
            policy: ElectrumTlsPolicy::Tofu {
                kind: PinKind::SpkiSha256,
                store,
            },
            verify_time_unix: Some(now),
        }
    }

    fn connect_tofu(
        addr: SocketAddr,
        now: u64,
        timeouts: ElectrumTimeouts,
    ) -> Result<ElectrumClient<ofw_electrum::ElectrumStream>, ElectrumError> {
        let mut store = MemoryPinStore::new();
        ElectrumClient::connect(
            &endpoint(addr),
            tofu_transport(&mut store, now),
            timeouts,
            ElectrumLimits::default(),
        )
    }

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
            connect: Duration::from_secs(3),
            request: Duration::from_secs(3),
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
                connect: Duration::from_secs(3),
                request: Duration::from_millis(120),
            };
            let mut client = connect_tofu(addr, now, timeouts).unwrap();
            thread::sleep(Duration::from_millis(180));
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
        let mut store = MemoryPinStore::new();
        let timeouts = ElectrumTimeouts {
            connect: Duration::from_millis(250),
            request: Duration::from_secs(2),
        };
        let mut stream =
            connect_transport(&endpoint(addr), tofu_transport(&mut store, now), timeouts).unwrap();
        thread::sleep(Duration::from_millis(300));
        stream.write_all(b"ping").unwrap();
        let mut reply = [0u8; 4];
        stream.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b"ping");
        handle.join().unwrap();
    }

    #[test]
    fn tls_handshake_stall_maps_to_electrum_timed_out() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (_tcp, _) = listener.accept().unwrap();
            thread::sleep(Duration::from_millis(500));
        });
        let timeouts = ElectrumTimeouts {
            connect: Duration::from_millis(150),
            request: Duration::from_secs(2),
        };
        let start = Instant::now();
        let err = connect_tofu(addr, now_unix(), timeouts).unwrap_err();
        assert!(matches!(err, ElectrumError::TimedOut), "got {err:?}");
        assert!(start.elapsed() < Duration::from_secs(1));
        handle.join().unwrap();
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

    struct SlowPinStore {
        inner: MemoryPinStore,
        get_delay: Duration,
        record_delay: Duration,
    }

    impl PinStore for SlowPinStore {
        fn get_pin(&self, target: &PinTarget) -> Result<Option<CertPin>, String> {
            thread::sleep(self.get_delay);
            self.inner.get_pin(target)
        }

        fn record_first_use(&mut self, target: &PinTarget, pin: CertPin) -> Result<(), String> {
            thread::sleep(self.record_delay);
            self.inner.record_first_use(target, pin)
        }
    }

    #[test]
    fn slow_pin_lookup_times_out_while_committed_first_use_succeeds() {
        let now = now_unix();
        let id = make_electrum_self_signed(&SERVER_KEY_A, 15, now);
        let (addr, handle) = spawn_tls_server(id, 2, |mut tls| {
            let _ = tls.read(&mut [0u8; 1]);
        });
        let mut store = SlowPinStore {
            inner: MemoryPinStore::new(),
            get_delay: Duration::ZERO,
            record_delay: Duration::from_millis(140),
        };
        let timeouts = ElectrumTimeouts {
            connect: Duration::from_millis(80),
            request: Duration::from_secs(2),
        };
        let s1 =
            connect_transport(&endpoint(addr), tofu_transport(&mut store, now), timeouts).unwrap();
        assert!(matches!(
            s1.tofu_outcome(),
            ofw_tls::TofuOutcome::PinnedFirstUse(_)
        ));
        drop(s1);
        store.get_delay = Duration::from_millis(140);
        store.record_delay = Duration::ZERO;
        let err = connect_transport(&endpoint(addr), tofu_transport(&mut store, now), timeouts)
            .unwrap_err();
        assert!(matches!(err, ElectrumError::TimedOut), "got {err:?}");
        handle.join().unwrap();
    }
}
