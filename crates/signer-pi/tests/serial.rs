//! The serial link, on a pseudo-terminal standing in for the USB gadget's `/dev/ttyGS0`.

use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
use nix::pty::openpty;
use signer_core::transport::Transport;
use signer_pi::serial::SerialLink;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_millis(200);

/// The host's end of a pseudo-terminal, and the path of the signer's end.
fn host() -> (File, PathBuf) {
    let pair = openpty(None, None).unwrap();
    let path = nix::unistd::ttyname(&pair.slave).unwrap();
    // The signer opens its end by path, like the gadget's tty, so this handle is dropped.
    drop(pair.slave);
    (File::from(pair.master), path)
}

fn read_all(link: &mut SerialLink, want: usize) -> Vec<u8> {
    let mut got = vec![];
    let deadline = Instant::now() + Duration::from_secs(2);
    while got.len() < want && Instant::now() < deadline {
        let mut buf = [0u8; 64];
        let n = link.read(&mut buf, WAIT).unwrap();
        got.extend_from_slice(&buf[..n]);
    }
    got
}

fn host_reads(host: &mut File) -> Vec<u8> {
    let mut fds = [PollFd::new(host.as_fd(), PollFlags::POLLIN)];
    let timeout = PollTimeout::try_from(WAIT).unwrap();
    if poll(&mut fds, timeout).unwrap() == 0 {
        return vec![];
    }
    let mut buf = [0u8; 64];
    let n = host.read(&mut buf).unwrap();
    buf[..n].to_vec()
}

/// Raw: every byte goes through as it is, both ways, and nothing comes back as an echo.
#[test]
fn bytes_pass_unchanged_both_ways() {
    let (mut host, path) = host();
    let mut link = SerialLink::new(&path);
    assert_eq!(link.read(&mut [0; 8], WAIT).unwrap(), 0, "nothing sent yet");

    let frame = [0x00, 0xff, 0x5d, b'\r', b'\n', 0x03, 0x7f, 0x11];
    host.write_all(&frame).unwrap();
    assert_eq!(read_all(&mut link, frame.len()), frame);
    assert_eq!(host_reads(&mut host), [], "echoed");

    link.write_all(&frame).unwrap();
    assert_eq!(host_reads(&mut host), frame);
}

/// A frame that can't reach the app whole is `TimedOut`: the session then restarts.
fn undelivered(result: std::io::Result<()>) -> bool {
    matches!(result, Err(e) if e.kind() == std::io::ErrorKind::TimedOut)
}

/// No gadget port (the cable is out, or the gadget isn't up yet): reads wait and find nothing,
/// and writes go undelivered.
#[test]
fn no_port_reads_nothing_and_writes_dont_get_through() {
    let dir = tempfile::tempdir().unwrap();
    let mut link = SerialLink::new(&dir.path().join("ttyGS0"));
    let started = Instant::now();
    assert_eq!(link.read(&mut [0; 8], WAIT).unwrap(), 0);
    assert!(started.elapsed() >= WAIT, "waited, not spun");
    assert!(undelivered(link.write_all(b"hello")));
}

/// A host that stops reading partway through a frame: the rest of it is dropped, and the link
/// says so, so no later frame is written onto the end of half a frame.
#[test]
fn a_host_that_stops_reading_cuts_a_frame_short() {
    let (_host, path) = host();
    let mut link = SerialLink::new(&path);
    assert_eq!(link.read(&mut [0; 8], WAIT).unwrap(), 0);
    let big = vec![0x55; 1 << 20];
    assert!(undelivered(link.write_all(&big)));
}

/// The host going away (an unplugged cable) isn't an error: the link waits for it to return.
#[test]
fn the_host_hanging_up_is_not_an_error() {
    let (host, path) = host();
    let mut link = SerialLink::new(&path);
    assert_eq!(link.read(&mut [0; 8], WAIT).unwrap(), 0);
    drop(host);

    let started = Instant::now();
    for _ in 0..3 {
        assert_eq!(link.read(&mut [0; 8], WAIT).unwrap(), 0);
    }
    assert!(
        started.elapsed() >= 2 * WAIT,
        "a hung-up port must not spin"
    );
    assert!(undelivered(link.write_all(b"hello")));
}
