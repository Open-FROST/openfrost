//! Check the boundary between an idle poll and an interrupted frame.
#![forbid(unsafe_code)]
mod peer;

use ofw_ws::{Limits, Message, WebSocket, WsError};
use peer::{
    frame, frames, sent_frames, serving, serving_with, Peer, CONTINUATION, FIN, PING, PONG, TEXT,
};
use std::io::{self, ErrorKind, Read, Write};

struct Paused {
    before: &'static [u8],
    pause: Option<ErrorKind>,
    next: Peer,
    block_flush: bool,
}

impl Read for Paused {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        if !self.before.is_empty() {
            return self.before.read(dst);
        }
        if let Some(kind) = self.pause.take() {
            return Err(kind.into());
        }
        self.next.read(dst)
    }
}

impl Write for Paused {
    fn write(&mut self, src: &[u8]) -> io::Result<usize> {
        self.next.write(src)
    }
    fn flush(&mut self) -> io::Result<()> {
        if self.block_flush {
            return Err(ErrorKind::TimedOut.into());
        }
        Ok(())
    }
}

fn paused(before: &'static [u8], kind: ErrorKind, block_flush: bool) -> WebSocket<Paused> {
    let stream = Paused {
        before,
        pause: Some(kind),
        next: Peer::serving(frame(FIN | TEXT, b"hi")),
        block_flush,
    };
    WebSocket::from_upgraded(stream, Limits::default())
}

#[test]
fn only_steps_can_resume_after_an_idle_timeout() {
    for kind in [ErrorKind::WouldBlock, ErrorKind::TimedOut] {
        let mut ws = paused(&[], kind, false);
        assert_eq!(ws.read_step().unwrap(), None);
        ws.send_text("next").unwrap();
        assert_eq!(ws.read_step().unwrap(), Some(Message::Text("hi".into())));
        let mut ws = paused(&[], kind, false);
        assert!(matches!(ws.read(), Err(WsError::Io(_))));
        assert!(matches!(ws.read_step(), Err(WsError::Closed)));
    }
}

#[test]
fn a_timeout_after_any_progress_poisons_the_socket() {
    let prefixes: &[&[u8]] = &[
        &[FIN | TEXT],
        &[FIN | TEXT, 126, 0],
        &[FIN | TEXT, 2, b'a'],
        &[TEXT, 0],
        &[TEXT, 0, FIN | PING, 0],
    ];
    for prefix in prefixes {
        for kind in [ErrorKind::WouldBlock, ErrorKind::TimedOut] {
            let mut ws = paused(prefix, kind, false);
            assert!(matches!(ws.read_step(), Err(WsError::Io(_))));
            assert!(matches!(ws.read(), Err(WsError::Closed)));
            assert!(matches!(ws.send_text("late"), Err(WsError::Closed)));
        }
    }
}

#[test]
fn a_pong_flush_timeout_poisons_the_socket() {
    let mut ws = paused(&[FIN | PING, 0], ErrorKind::WouldBlock, true);
    assert!(matches!(ws.read_step(), Err(WsError::Io(e)) if e.kind()==ErrorKind::TimedOut));
    assert!(matches!(ws.read_step(), Err(WsError::Closed)));
}

#[test]
fn yield_only_between_messages() {
    let mut ws = serving(frames(&[
        frame(FIN | PING, b"before"),
        frame(FIN | PONG, b""),
        frame(TEXT, b"h"),
        frame(FIN | PING, b"during"),
        frame(FIN | CONTINUATION, b"i"),
    ]));
    assert_eq!(ws.read_step().unwrap(), None);
    assert_eq!(ws.read_step().unwrap(), None);
    assert_eq!(ws.read_step().unwrap(), Some(Message::Text("hi".into())));
    let pongs = sent_frames(&ws.get_ref().written);
    assert_eq!(pongs[0].payload, b"before");
    assert_eq!(pongs[1].payload, b"during");
}

#[test]
fn mixed_calls_share_the_frame_limit_until_a_message_arrives() {
    let limits = Limits {
        max_frames: 2,
        ..Limits::default()
    };
    let pair = frames(&[frame(FIN | PONG, b""), frame(FIN | TEXT, b"a")]);
    let mut ws = serving_with(pair.repeat(2), limits);
    for _ in 0..2 {
        assert_eq!(ws.read_step().unwrap(), None);
        assert_eq!(ws.read().unwrap(), Message::Text("a".into()));
    }
    for step in [false, true] {
        let mut ws = serving_with(frame(FIN | PING, b"").repeat(2), limits);
        assert_eq!(ws.read_step().unwrap(), None);
        let result = if step {
            ws.read_step()
        } else {
            ws.read().map(Some)
        };
        assert!(matches!(result, Err(WsError::TooManyFrames)));
        assert!(matches!(ws.read_step(), Err(WsError::Closed)));
    }
}
