#![deny(clippy::undocumented_unsafe_blocks)]

mod common;
use common::Pair;
use ofw_serial::{open, Error};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};

fn attributes(pair: &Pair) -> libc::termios {
    let mut settings = std::mem::MaybeUninit::<libc::termios>::zeroed();
    // SAFETY: the slave is live and the output has the size and alignment of termios.
    let rc = unsafe { libc::tcgetattr(pair.slave.as_raw_fd(), settings.as_mut_ptr()) };
    assert_eq!(rc, 0);
    // SAFETY: all termios fields are integers or arrays of integers. Zero is valid
    // even for trailing fields that tcgetattr can leave untouched on musl.
    unsafe { settings.assume_init() }
}

fn apply(pair: &Pair, settings: &libc::termios) {
    // SAFETY: the slave is open and the terminal settings remain live for this call.
    let rc = unsafe { libc::tcsetattr(pair.slave.as_raw_fd(), libc::TCSANOW, settings) };
    assert_eq!(rc, 0);
}

#[cfg(target_os = "macos")]
#[test]
fn first_write_reaches_the_peer_even_after_output_flushing() {
    let mut pair = Pair::new();
    let mut settings = attributes(&pair);
    settings.c_lflag |= libc::FLUSHO;
    apply(&pair, &settings);
    assert_ne!(attributes(&pair).c_lflag & libc::FLUSHO, 0);

    assert_first_write(&mut pair);
    assert_eq!(attributes(&pair).c_lflag & libc::FLUSHO, 0);
}

#[test]
fn raw_flags_disable_parity_echo_and_both_kinds_of_flow_control() {
    let pair = Pair::new();
    let mut old = attributes(&pair);
    old.c_iflag |= libc::IMAXBEL | libc::IGNPAR | libc::INPCK;
    #[cfg(target_os = "linux")]
    {
        old.c_iflag |= libc::IUCLC;
    }
    old.c_oflag |= libc::ONLCR;
    apply(&pair, &old);
    let _port = open(&pair.path).unwrap();
    let settings = attributes(&pair);
    assert_eq!(settings.c_iflag, 0);
    assert_eq!(settings.c_oflag, 0);
    assert_eq!(settings.c_lflag, 0);
    assert_eq!(settings.c_cc[libc::VMIN], 1);
    assert_eq!(settings.c_cc[libc::VTIME], 0);
    let forbidden = libc::CRTSCTS | libc::CSTOPB | libc::PARENB | libc::HUPCL;
    assert_eq!(settings.c_cflag & forbidden, 0);
    assert_ne!(settings.c_cflag & libc::CREAD, 0);
    assert_eq!(settings.c_cflag & libc::CSIZE, libc::CS8);
    assert_ne!(settings.c_cflag & libc::CLOCAL, 0);
    // SAFETY: the settings are initialized and only borrowed during these calls.
    let (input, output) = unsafe { (libc::cfgetispeed(&settings), libc::cfgetospeed(&settings)) };
    assert_eq!(output, libc::B19200);
    assert!(input == 0 || input == output);
}

#[test]
fn expired_calls_do_not_consume_ready_bytes_or_write_anything() {
    let mut pair = Pair::new();
    let mut port = open(&pair.path).unwrap();
    pair.master.write_all(b"a").unwrap();
    let expired = Instant::now();
    assert!(matches!(port.write(b"z", expired), Err(Error::Timeout)));
    let mut b = [0; 1];
    assert!(matches!(port.read(&mut b, expired), Err(Error::Timeout)));
    let deadline = Instant::now() + Duration::from_secs(1);
    assert_eq!(port.read(&mut b, deadline).unwrap(), 1);
    assert_eq!(b, [b'a']);
    assert_eq!(port.write(b"b", deadline).unwrap(), 1);
    common::read_reply(&mut pair.master, &mut b, deadline);
    assert_eq!(b, [b'b']);
}

#[test]
fn empty_buffers_need_no_io() {
    let pair = Pair::new();
    let mut port = open(&pair.path).unwrap();
    drop(pair.master);
    assert_eq!(port.read(&mut [], Instant::now()).unwrap(), 0);
    assert_eq!(port.write(&[], Instant::now()).unwrap(), 0);
}

#[test]
fn missing_device_and_non_terminal_are_distinct() {
    assert!(matches!(
        open("/dev/cu.no-such-ofw-serial-port"),
        Err(Error::Disconnected)
    ));
    let result = open("/dev/null");
    assert!(matches!(result, Err(Error::NotTerminal)), "{result:?}");
}

#[test]
fn port_paths_are_bounded_and_absolute_before_open() {
    for invalid in [
        "ttyACM0",
        "/dev/cu.\0extra",
        &format!("/{}", "a".repeat(libc::PATH_MAX as usize)),
    ] {
        assert!(matches!(open(invalid), Err(Error::InvalidPath)));
    }
}

#[test]
fn timeout_does_not_consume_a_later_byte_or_close_the_port() {
    let mut pair = Pair::new();
    let mut port = open(&pair.path).unwrap();
    let start = Instant::now();
    let mut bytes = [0xa5; 3];
    let first = port.read(&mut bytes, start + Duration::from_millis(5));
    assert!(matches!(first, Err(Error::Timeout)));
    assert_eq!(bytes, [0xa5; 3]);
    pair.master.write_all(b"x").unwrap();
    let n = port
        .read(&mut bytes, Instant::now() + Duration::from_secs(1))
        .unwrap();
    assert_eq!(n, 1);
    assert_eq!(bytes, [b'x', 0xa5, 0xa5]);
}

fn assert_first_write(pair: &mut Pair) {
    let mut port = open(&pair.path).unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    assert_eq!(port.write(b"x", deadline).unwrap(), 1);
    let mut reply = [0];
    common::read_reply(&mut pair.master, &mut reply, deadline);
    assert_eq!(reply, *b"x");
}

#[test]
fn a_previous_output_stop_does_not_block_the_first_write() {
    let mut pair = Pair::new();
    // SAFETY: the slave is open and TCOOFF suspends its output.
    let rc = unsafe { libc::tcflow(pair.slave.as_raw_fd(), libc::TCOOFF) };
    assert_eq!(rc, 0);
    assert_first_write(&mut pair);
}

#[test]
fn a_peer_xoff_does_not_block_the_first_write() {
    const XOFF: u8 = 0x13;
    let mut pair = Pair::new();
    let mut settings = attributes(&pair);
    settings.c_iflag |= libc::IXON;
    settings.c_cc[libc::VSTOP] = XOFF;
    apply(&pair, &settings);
    pair.master.write_all(&[XOFF]).unwrap();
    assert_first_write(&mut pair);
}

#[test]
fn opening_discards_input_from_the_previous_session() {
    let mut pair = Pair::new();
    let mut settings = attributes(&pair);
    settings.c_lflag &= !libc::ECHO;
    apply(&pair, &settings);
    pair.master.write_all(b"old\n").unwrap();
    let mut ready = libc::pollfd {
        fd: pair.slave.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    const GUARD_MS: libc::c_int = 1000;
    // SAFETY: ready is writable and the slave remains open through this bounded poll.
    let rc = unsafe { libc::poll(&mut ready, 1, GUARD_MS) };
    assert_eq!(rc, 1);
    assert_ne!(ready.revents & libc::POLLIN, 0);

    let mut port = open(&pair.path).unwrap();
    pair.master.write_all(b"x").unwrap();
    let mut reply = [0];
    let deadline = Instant::now() + Duration::from_secs(1);
    assert_eq!(port.read(&mut reply, deadline).unwrap(), 1);
    assert_eq!(reply, *b"x");
}

#[cfg(target_os = "macos")]
#[test]
fn opening_discards_stopped_output_before_resuming() {
    let mut pair = Pair::new();
    // SAFETY: the slave is open and TCOOFF suspends its output.
    let rc = unsafe { libc::tcflow(pair.slave.as_raw_fd(), libc::TCOOFF) };
    assert_eq!(rc, 0);
    // SAFETY: the live slave takes an integer flag argument to F_SETFL.
    let rc = unsafe { libc::fcntl(pair.slave.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) };
    assert_eq!(rc, 0);
    pair.slave.write_all(b"old").unwrap();
    assert_first_write(&mut pair);
}

#[cfg(target_os = "linux")]
#[test]
fn a_saved_echo_can_precede_the_first_write_only_once() {
    use std::io::Read;
    let mut pair = Pair::new();
    let mut settings = attributes(&pair);
    settings.c_lflag |= libc::ECHO | libc::ICANON;
    settings.c_oflag = 0;
    apply(&pair, &settings);
    let fd = pair.slave.as_raw_fd();
    // SAFETY: the slave remains open. TCOOFF stops its output before the peer writes.
    assert_eq!(unsafe { libc::tcflow(fd, libc::TCOOFF) }, 0);
    pair.master.write_all(b"old\n").unwrap();
    // Wait for the line discipline to consume the line and queue its echo.
    let mut ready = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    const GUARD_MS: libc::c_int = 1000;
    // SAFETY: ready is writable and the slave remains open during the call.
    assert_eq!(unsafe { libc::poll(&mut ready, 1, GUARD_MS) }, 1);
    assert_ne!(ready.revents & libc::POLLIN, 0);
    let mut prior = [0; 4];
    pair.slave.read_exact(&mut prior).unwrap();
    assert_eq!(&prior, b"old\n");
    expect_resumed_writes(&mut pair);
}

#[cfg(target_os = "linux")]
fn expect_resumed_writes(pair: &mut Pair) {
    let mut port = open(&pair.path).unwrap();
    let end = Instant::now() + Duration::from_secs(1);
    assert_eq!(port.write(b"x", end).unwrap(), 1);
    let mut first = [0];
    common::read_reply(&mut pair.master, &mut first, end);
    if first == *b"o" {
        let mut tail = [0; 4];
        common::read_reply(&mut pair.master, &mut tail, end);
        assert_eq!(&tail, b"ld\nx");
    } else {
        assert_eq!(&first, b"x");
    }
    assert_eq!(port.write(b"y", end).unwrap(), 1);
    common::read_reply(&mut pair.master, &mut first, end);
    assert_eq!(&first, b"y");
}
