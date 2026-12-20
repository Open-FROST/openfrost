#![deny(clippy::undocumented_unsafe_blocks)]

mod common;
use common::Pair;
use ofw_serial::{open, Error};
use std::io::Write;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_millis(50);
const LIMIT: Duration = Duration::from_secs(2);

#[test]
fn exclusive_until_drop() {
    let pair = Pair::new();
    let port = open(&pair.path).unwrap();
    let second = open(&pair.path);
    assert!(matches!(second, Err(Error::Busy)), "{second:?}");
    drop(port);
    open(&pair.path).unwrap();
}

#[test]
fn raw_round_trip_preserves_binary_and_caps_the_read() {
    let mut pair = Pair::new();
    let mut port = open(&pair.path).unwrap();
    drop(pair.slave);
    let bytes = b"\x00\r\n\x03\x11\x13\xff";
    let deadline = Instant::now() + LIMIT;
    pair.master.write_all(bytes).unwrap();
    let mut received = Vec::new();
    while received.len() < bytes.len() {
        let mut chunk = [0; 3];
        let n = port.read(&mut chunk, deadline).unwrap();
        assert!((1..=chunk.len()).contains(&n));
        received.extend_from_slice(&chunk[..n]);
    }
    assert_eq!(received, bytes);
    assert_eq!(port.write(bytes, deadline).unwrap(), bytes.len());
    let mut reply = [0; 7];
    common::read_reply(&mut pair.master, &mut reply, deadline);
    assert_eq!(&reply, bytes);
}

#[test]
fn idle_read_times_out() {
    let pair = Pair::new();
    let mut port = open(&pair.path).unwrap();
    let start = Instant::now();
    let result = port.read(&mut [0; 1], start + WAIT);
    assert!(matches!(result, Err(Error::Timeout)));
    assert!((WAIT..LIMIT).contains(&start.elapsed()));
}

#[test]
fn a_peer_that_never_reads_cannot_block_a_write() {
    let pair = Pair::new();
    let mut port = open(&pair.path).unwrap();
    let start = Instant::now();
    let mut total = 0;
    let data = [0u8; 8192];
    loop {
        match port.write(&data, start + WAIT) {
            Ok(n) if n > 0 => total += n,
            Err(Error::Timeout) => break,
            result => panic!("unexpected write result {result:?}"),
        }
    }
    assert!(total > 0);
    assert!((WAIT..LIMIT).contains(&start.elapsed()));
}

#[test]
fn peer_hangup_is_distinct_from_timeout() {
    let pair = Pair::new();
    let mut port = open(&pair.path).unwrap();
    drop(pair.master);
    let deadline = Instant::now() + LIMIT;
    assert!(matches!(
        port.read(&mut [0; 1], deadline),
        Err(Error::Disconnected)
    ));
    assert!(matches!(
        port.write(b"x", deadline),
        Err(Error::Disconnected)
    ));
}

#[test]
fn master_reads_cannot_block_past_the_test_guard() {
    use std::os::fd::AsRawFd;
    let pair = Pair::new();
    // SAFETY: the master stays open and F_GETFL takes no extra arguments.
    let flags = unsafe { libc::fcntl(pair.master.as_raw_fd(), libc::F_GETFL) };
    assert!(flags >= 0);
    assert_ne!(flags & libc::O_NONBLOCK, 0);
}

#[test]
fn a_draining_peer_still_gets_a_bounded_write() {
    const CHUNK: usize = 256;
    const MESSAGE: usize = 1024 * CHUNK;
    let mut pair = Pair::new();
    let mut port = open(&pair.path).unwrap();
    let data = vec![b'x'; MESSAGE];
    let mut reply = vec![0; MESSAGE];
    let deadline = Instant::now() + LIMIT;
    std::thread::scope(|scope| {
        scope.spawn(|| common::read_reply(&mut pair.master, &mut reply, deadline));
        let mut remaining = &data[..];
        while !remaining.is_empty() {
            let n = port.write(remaining, deadline).unwrap();
            assert!((1..=CHUNK).contains(&n), "accepted {n} bytes");
            remaining = &remaining[n..];
        }
    });
    assert_eq!(reply, data);
}
