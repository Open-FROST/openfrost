//! The laptop's end of the cable: the reset signal on every port it takes up or lets go of, and a
//! port that fails dropped without stopping the session.

use signer_core::transport::Transport;
use signer_laptop::cable::Cable;
use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The protocol's reset signal: frame kind `0x03`, on its own.
const RESET: u8 = 0x03;
const BRIEFLY: Duration = Duration::from_millis(1);

#[derive(Default)]
struct Line {
    written: Vec<u8>,
    to_read: VecDeque<u8>,
    broken: bool,
    /// Writes time out, as on a line the app stopped reading.
    stalled: bool,
    /// Something the user does while the cable is reading this port.
    meanwhile: Option<Box<dyn FnOnce() + Send>>,
}

/// A port whose line has its other end held by the test.
#[derive(Clone, Default)]
struct FakePort(Arc<Mutex<Line>>);

impl FakePort {
    fn written(&self) -> Vec<u8> {
        self.0.lock().unwrap().written.clone()
    }
    fn arrives(&self, bytes: &[u8]) {
        self.0.lock().unwrap().to_read.extend(bytes);
    }
    fn unplug(&self) {
        self.0.lock().unwrap().broken = true;
    }
}

impl Transport for FakePort {
    fn read(&mut self, buf: &mut [u8], _: Duration) -> io::Result<usize> {
        let meanwhile = self.0.lock().unwrap().meanwhile.take();
        meanwhile.into_iter().for_each(|act| act());
        let mut line = self.0.lock().unwrap();
        if line.broken {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "unplugged"));
        }
        let n = buf.len().min(line.to_read.len());
        for (slot, byte) in buf.iter_mut().zip(line.to_read.drain(..n)) {
            *slot = byte;
        }
        Ok(n)
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut line = self.0.lock().unwrap();
        if line.broken {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "unplugged"));
        }
        if line.stalled {
            return Err(io::ErrorKind::TimedOut.into());
        }
        line.written.extend(bytes);
        Ok(())
    }
}

fn read(cable: &mut Cable<FakePort>) -> Vec<u8> {
    let mut buf = [0u8; 64];
    let n = cable.read(&mut buf, BRIEFLY).unwrap();
    buf[..n].to_vec()
}

/// A frame that can't reach the app whole is `TimedOut`, so the session starts over and waits
/// for the app's magic bytes (decision 16).
fn undelivered(written: io::Result<()>) -> bool {
    written.is_err_and(|e| e.kind() == io::ErrorKind::TimedOut)
}

#[test]
fn with_no_port_reads_wait_and_writes_go_nowhere() {
    let (mut cable, socket) = Cable::<FakePort>::new(|| {});
    let started = Instant::now();
    let mut buf = [0u8; 8];
    assert_eq!(cable.read(&mut buf, Duration::from_millis(20)).unwrap(), 0);
    assert!(started.elapsed() >= Duration::from_millis(20));
    assert!(undelivered(cable.write_all(b"lost")));
    assert_eq!(socket.failure(), None);
}

#[test]
fn a_port_gets_the_reset_signal_before_anything_else() {
    let (mut cable, socket) = Cable::new(|| {});
    let port = FakePort::default();
    socket.plug(port.clone());
    port.arrives(b"hello");

    assert_eq!(read(&mut cable), b"hello");
    cable.write_all(b"hi").unwrap();
    assert_eq!(port.written(), [RESET, b'h', b'i']);
}

#[test]
fn changing_ports_resets_both() {
    let (mut cable, socket) = Cable::new(|| {});
    let (first, second) = (FakePort::default(), FakePort::default());
    socket.plug(first.clone());
    read(&mut cable);
    socket.plug(second.clone());
    second.arrives(b"x");

    assert_eq!(read(&mut cable), b"x");
    assert_eq!(first.written(), [RESET, RESET]);
    assert_eq!(second.written(), [RESET]);
}

#[test]
fn a_port_that_fails_is_dropped_and_the_window_hears_why() {
    let (mut cable, socket) = Cable::new(|| {});
    let port = FakePort::default();
    socket.plug(port.clone());
    read(&mut cable);
    port.unplug();

    assert!(read(&mut cable).is_empty());
    assert_eq!(socket.failure().as_deref(), Some("unplugged"));
    assert!(undelivered(cable.write_all(b"lost")));

    let again = FakePort::default();
    socket.plug(again.clone());
    read(&mut cable);
    assert_eq!(socket.failure(), None, "a new port, a clean slate");
    assert_eq!(again.written(), [RESET]);
}

/// The user plugs in a new port while the old one is failing: the old failure doesn't stick to
/// the new port.
#[test]
fn a_failure_from_the_port_before_doesnt_outlive_the_new_one() {
    let woken = Arc::new(AtomicUsize::new(0));
    let counter = woken.clone();
    let (mut cable, socket) = Cable::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    let (old, new) = (FakePort::default(), FakePort::default());
    socket.plug(old.clone());
    read(&mut cable);
    let (plugging, replacement) = (socket.clone(), new.clone());
    old.0.lock().unwrap().meanwhile = Some(Box::new(move || plugging.plug(replacement)));
    old.unplug();

    read(&mut cable);
    assert_eq!(woken.load(Ordering::SeqCst), 1, "the old port failed");
    cable.write_all(b"x").unwrap();
    assert_eq!(socket.failure(), None);
    assert_eq!(
        woken.load(Ordering::SeqCst),
        2,
        "and the window hears it's over"
    );
    assert_eq!(new.written(), [RESET, b'x']);
}

#[test]
fn a_failing_port_wakes_the_window() {
    let woken = Arc::new(AtomicUsize::new(0));
    let counter = woken.clone();
    let (mut cable, socket) = Cable::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    let port = FakePort::default();
    socket.plug(port.clone());
    read(&mut cable);
    assert_eq!(woken.load(Ordering::SeqCst), 0);

    port.unplug();
    read(&mut cable);
    assert_eq!(woken.load(Ordering::SeqCst), 1);
}

#[test]
fn a_port_that_fails_writing_is_dropped_too() {
    let (mut cable, socket) = Cable::new(|| {});
    let port = FakePort::default();
    socket.plug(port.clone());
    read(&mut cable);
    port.unplug();

    assert!(undelivered(cable.write_all(b"frame")));
    assert_eq!(socket.failure().as_deref(), Some("unplugged"));
}

/// A write that times out leaves the port plugged in: the port works, but the app missed part of
/// a frame.
#[test]
fn a_write_that_times_out_keeps_the_port() {
    let (mut cable, socket) = Cable::new(|| {});
    let port = FakePort::default();
    socket.plug(port.clone());
    read(&mut cable);
    port.0.lock().unwrap().stalled = true;

    assert!(undelivered(cable.write_all(b"half")));
    assert_eq!(socket.failure(), None);
    port.0.lock().unwrap().stalled = false;
    cable.write_all(b"next").unwrap();
    assert_eq!(port.written(), [&[RESET][..], b"next"].concat());
}

#[test]
fn letting_go_of_the_cable_resets_its_port() {
    let (mut cable, socket) = Cable::new(|| {});
    let port = FakePort::default();
    socket.plug(port.clone());
    read(&mut cable);

    drop(cable);
    assert_eq!(port.written(), [RESET, RESET]);
}
