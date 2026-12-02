//! The Pi signer serving over its serial link: the handshake's first step on a pseudo-terminal
//! standing in for the USB gadget, and a stop when the buttons fail.

use nix::fcntl::{fcntl, FcntlArg, OFlag};
use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
use nix::pty::openpty;
use signer_core::storage::StateDir;
use signer_pi::input::{Buttons, Pressed, SystemClock};
use signer_pi::screen::content;
use signer_pi::screen::draw::{self, Footer};
use signer_pi::screen::frame::Frame;
use signer_pi::screen::page::Page;
use signer_pi::screen::Display;
use signer_pi::serial::SerialLink;
use signer_pi::serve::serve;
use signer_pi::ui::PiUi;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Magic bytes from the app, and the signer's reply (section 1 of the protocol).
const FROM_APP: [u8; 8] = [0x00, 0xff, 0x5d, 0xa3, 0x85, 0xd4, 0xee, 0x5a];
const FROM_SIGNER: [u8; 8] = [0x00, 0xff, 0xe4, 0x31, 0xb8, 0x02, 0x8b, 0x08];

/// A screen that keeps the last frame it was shown.
#[derive(Clone, Default)]
struct Screen(Arc<Mutex<Option<Frame>>>);

impl Display for Screen {
    fn show(&mut self, frame: &Frame) -> io::Result<()> {
        *self.0.lock().unwrap() = Some(frame.clone());
        Ok(())
    }
}

/// The ready screen, drawn by the signer.
fn ready() -> Frame {
    let mut frame = Frame::default();
    let footer = Footer {
        hint: "",
        progress: None,
    };
    draw::page(&mut frame, &content::idle(), 0, &footer);
    frame
}

/// Buttons nobody presses, which break once the test sets their flag.
struct Breakable(Arc<AtomicBool>);

impl Buttons for Breakable {
    fn read(&mut self) -> io::Result<Pressed> {
        match self.0.load(Ordering::SeqCst) {
            true => Err(io::Error::other("the buttons broke")),
            false => Ok(Pressed::NONE),
        }
    }
}

/// Plays the app: magic bytes every 100 ms, as the app writes them, until the signer replies.
/// Until the signer opens its end of the port, the host's end may fail to write or read.
fn handshake(host: &mut File) -> Vec<u8> {
    let until = Instant::now() + Duration::from_secs(10);
    let mut got = vec![];
    while Instant::now() < until && !contains(&got, &FROM_SIGNER) {
        if got.is_empty() {
            let _ = host.write_all(&FROM_APP);
        }
        let mut fds = [PollFd::new(host.as_fd(), PollFlags::POLLIN)];
        if poll(&mut fds, PollTimeout::from(100u16)).unwrap_or(0) == 0 {
            continue;
        }
        let mut buf = [0u8; 256];
        match host.read(&mut buf) {
            Ok(n) if n > 0 => got.extend_from_slice(&buf[..n]),
            _ => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    got
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[test]
fn answers_the_app_over_the_serial_link_until_the_buttons_fail() {
    let pair = openpty(None, None).unwrap();
    let port = nix::unistd::ttyname(&pair.slave).unwrap();
    drop(pair.slave);
    let mut host = File::from(pair.master);
    // Non-blocking: until the signer opens its end, the host's end reports a hang-up.
    fcntl(host.as_raw_fd(), FcntlArg::F_SETFL(OFlag::O_NONBLOCK)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let state_path = dir.path().join("signer");
    let broken = Arc::new(AtomicBool::new(false));

    let buttons = Breakable(broken.clone());
    let screen = Screen::default();
    let shown = screen.clone();
    let signer = std::thread::spawn(move || {
        let state = StateDir::create(&state_path, "pw").unwrap();
        let mut ui = PiUi::new(screen, buttons, SystemClock::default());
        ui.tell(Page::new("Unlocking").say("This takes a moment."))?;
        serve(SerialLink::new(&port), &mut ui, state)
    });

    let reply = handshake(&mut host);
    assert!(contains(&reply, &FROM_SIGNER), "no reply: {reply:02x?}");
    // The reply goes out in the step before the screen is redrawn: give it a moment.
    let ready = ready();
    let until = Instant::now() + Duration::from_secs(5);
    while *shown.0.lock().unwrap() != Some(ready.clone()) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        *shown.0.lock().unwrap() == Some(ready),
        "serving, the signer shows it is ready"
    );

    broken.store(true, Ordering::SeqCst);
    let ended = signer.join().unwrap();
    assert_eq!(ended.unwrap_err().to_string(), "the buttons broke");
}
