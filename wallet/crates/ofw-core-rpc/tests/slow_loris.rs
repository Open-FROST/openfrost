//! Loopback Slow-Loris deadline test proving aggregate wall-clock enforcement.

#![forbid(unsafe_code)]

use std::io::{ErrorKind, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ofw_core_rpc::{
    AuthSource, ChainNetwork, CoreRpcClient, CoreRpcError, RpcAuth, RpcLimits, TcpConnector,
};
use ofw_http::HttpError;
use ofw_secret::Secret;

fn spawn_trickle_server() -> (
    std::net::SocketAddr,
    Arc<AtomicBool>,
    thread::JoinHandle<()>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("addr");
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = Arc::clone(&stop);
    let handle = thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
        let mut req_buf = [0u8; 512];
        let _ = stream.read(&mut req_buf);
        let trickle =
            b"HTTP/1.1 200 OK\r\nContent-Length: 40\r\n\r\n{\"result\":{},\"error\":null,\"id\":1}";
        for &byte in trickle {
            if stop_flag.load(Ordering::SeqCst) {
                break;
            }
            if stream.write_all(&[byte]).is_err() {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
    });
    (addr, stop, handle)
}

#[test]
fn slow_loris_trickle_fails_at_aggregate_wall_clock_deadline() {
    let (addr, stop, handle) = spawn_trickle_server();
    let conn = TcpConnector::new(addr, Duration::from_secs(1), Duration::from_millis(180))
        .expect("connector");
    let pw = Secret::from_bytes(b"pass");
    let auth = AuthSource::Static(RpcAuth::user_password("user", &pw).expect("auth"));
    let mut client =
        CoreRpcClient::new(conn, addr.to_string(), auth, RpcLimits::DEFAULT).expect("client");

    let start = Instant::now();
    let err = client
        .get_blockchain_info(ChainNetwork::Signet)
        .expect_err("slow trickle must time out");
    let elapsed = start.elapsed();

    stop.store(true, Ordering::SeqCst);
    let _ = handle.join();

    assert!(
        matches!(err, CoreRpcError::Http(HttpError::Io(ref io_err)) if io_err.kind() == ErrorKind::TimedOut),
        "expected TimedOut, got {err:?}"
    );
    assert!(
        elapsed < Duration::from_secs(1),
        "trickle took {elapsed:?}, bypassing aggregate 180ms deadline"
    );
}
