//! This module sends and reads messages over a connection whose handshake is done.

use std::fmt;
use std::io::{Read, Write};

use crate::frame::{read_header, read_payload, write_frame, Header, Opcode};
use crate::{Limits, Message, WsError};

mod message;
use message::{append, close_code, finish, is_sendable, payload_limit};

/// This is a WebSocket connection, as a client (RFC 6455).
///
/// Every frame it sends is masked with a fresh random key. It answers each ping with a pong until
/// the server's close frame arrives, and answers that close frame with its own. A failed read or
/// send closes the connection, and a protocol error first sends a close frame with the status
/// code RFC 6455 gives for the error.
pub struct WebSocket<S, R = fn(&mut [u8]) -> std::io::Result<()>> {
    random: R,
    stream: S,
    limits: Limits,
    /// A close frame went out, so no other message may follow. Pongs are still sent.
    sent_close: bool,
    /// Leading control frames count even if a step returned between them.
    leading: usize,
    /// The server's close frame came in, or the connection failed, so nothing more is read.
    closed: bool,
}

impl<S: Read + Write> WebSocket<S> {
    /// `from_upgraded` wraps a stream whose opening handshake is done, so the next byte the
    /// stream gives starts a frame. [`connect`](crate::connect) is the usual way to get a
    /// connection.
    pub fn from_upgraded(stream: S, limits: Limits) -> Self {
        Self::from_upgraded_with_random(stream, limits, ofw_os::random_bytes)
    }
}

impl<S: Read + Write, R: FnMut(&mut [u8]) -> std::io::Result<()>> WebSocket<S, R> {
    /// Wrap an upgraded stream with a fallible CSPRNG for frame masks.
    /// On success the source must fill the entire slice.
    pub fn from_upgraded_with_random(stream: S, limits: Limits, random: R) -> Self {
        Self {
            random,
            stream,
            limits,
            sent_close: false,
            leading: 0,
            closed: false,
        }
    }

    /// `get_ref` gives the stream underneath.
    pub fn get_ref(&self) -> &S {
        &self.stream
    }

    /// `send_text` sends `text` as one text message.
    pub fn send_text(&mut self, text: &str) -> Result<(), WsError> {
        self.send(Opcode::Text, text.as_bytes())
    }

    /// `send_binary` sends `data` as one binary message.
    pub fn send_binary(&mut self, data: &[u8]) -> Result<(), WsError> {
        self.send(Opcode::Binary, data)
    }

    /// `read` reads the next message, and answers any ping that comes before the message.
    ///
    /// It takes at most [`Limits::max_frames`] frames, control frames included. When those frames
    /// hold neither a whole message nor a close, `read` fails with [`WsError::TooManyFrames`].
    ///
    /// A [`Message::Close`] ends the connection, after the client sends its own close frame if it
    /// hasn't yet. The server's close reason is checked and dropped.
    ///
    /// `read` keeps no clock. It reads frames and writes pongs and close frames, so the stream
    /// must bound each read, write and flush by the time left until one deadline from the caller,
    /// as the [crate docs](crate) explain. A check of the deadline before each call isn't enough,
    /// because a pong's write can start just before the deadline and block long past it. Without
    /// a deadline, a server that stops sending or stops reading holds `read` for as long as it
    /// likes.
    ///
    /// A timeout error from the stream usually ends `read` with [`WsError::Io`] and fails the
    /// connection, because a frame cut short leaves the stream out of step. A failed write of the
    /// client's answer to the server's close is ignored, and `read` gives the close. A failed
    /// write of the close frame for a protocol error is ignored too, and `read` gives the
    /// protocol error. A failed mask draw always gives [`WsError::Entropy`].
    pub fn read(&mut self) -> Result<Message, WsError> {
        self.receive(false)?.ok_or(WsError::TooManyFrames)
    }

    /// Read one message or handle one leading ping or pong and return `Ok(None)`.
    /// After a fragment, continue through control frames until the message ends.
    /// Consecutive steps and [`read`](Self::read) share the frame limit until then.
    ///
    /// Only a timeout (`TimedOut` or `WouldBlock`) before the first byte of a step
    /// returns `Ok(None)` and leaves the socket usable. Any later timeout poisons
    /// the socket, even between fragments or while writing or flushing a pong.
    /// Close and protocol errors keep the outcomes documented for `read`.
    /// The same absolute [deadline rules](crate) apply to all I/O.
    pub fn read_step(&mut self) -> Result<Option<Message>, WsError> {
        self.receive(true)
    }

    fn receive(&mut self, step: bool) -> Result<Option<Message>, WsError> {
        if self.closed {
            return Err(WsError::Closed);
        }
        let message = self.read_message(step);
        match &message {
            Err(error) => self.fail(error)?,
            Ok(Some(_)) => self.leading = 0,
            Ok(None) => {}
        }
        message
    }

    /// `close` sends a close frame with `code`, once, and a second call does nothing. The
    /// connection still reads messages and answers pings until the server's own close frame
    /// arrives, and sends no other message.
    ///
    /// # Errors
    ///
    /// A code that RFC 6455 doesn't let an endpoint send, such as 1005 or 1006, gives
    /// [`WsError::BadClose`], and nothing is sent. After the server's close frame or a failure,
    /// `close` gives [`WsError::Closed`].
    pub fn close(&mut self, code: u16) -> Result<(), WsError> {
        if self.closed {
            return Err(WsError::Closed);
        }
        if !is_sendable(code) {
            return Err(WsError::BadClose);
        }
        if self.sent_close {
            return Ok(());
        }
        let sent = self.write(Opcode::Close, &code.to_be_bytes());
        self.sent_close = true;
        sent
    }

    /// `send` sends one message, unless a close frame was already sent.
    fn send(&mut self, opcode: Opcode, payload: &[u8]) -> Result<(), WsError> {
        if self.sent_close {
            return Err(WsError::Closed);
        }
        self.write(opcode, payload)
    }

    /// `write` sends one frame. A failed write closes the connection, because a frame cut short
    /// leaves the stream out of step.
    fn write(&mut self, opcode: Opcode, payload: &[u8]) -> Result<(), WsError> {
        let written = write_frame(&mut self.stream, opcode, payload, &mut self.random);
        if written.is_err() {
            self.sent_close = true;
            self.closed = true;
        }
        written
    }

    /// `read_message` takes frames until a whole message or a close arrives, and fails after
    /// `max_frames` frames with neither.
    fn read_message(&mut self, step: bool) -> Result<Option<Message>, WsError> {
        let mut started = None;
        for _ in self.leading..self.limits.max_frames {
            let pause = step && started.is_none();
            let Some(header) = self.header(pause)? else {
                return Ok(None);
            };
            let limit = payload_limit(&header, started.as_ref(), self.limits)?;
            let payload = read_payload(&mut self.stream, header.length, limit)?;
            let (kind, mut data) = match header.opcode {
                Opcode::Ping | Opcode::Pong => {
                    if self.control(header.opcode, &payload, pause)? {
                        return Ok(None);
                    }
                    continue;
                }
                Opcode::Close => return self.receive_close(&payload).map(Some),
                Opcode::Continuation => started.take().ok_or(WsError::BadFragment)?,
                Opcode::Text | Opcode::Binary => (header.opcode, Vec::new()),
            };
            append(&mut data, payload, self.limits.max_message)?;
            if header.fin {
                return finish(kind, data).map(Some);
            }
            started = Some((kind, data));
        }
        Err(WsError::TooManyFrames)
    }

    fn header(&mut self, pause: bool) -> Result<Option<Header>, WsError> {
        if pause {
            crate::frame::step_header(&mut self.stream)
        } else {
            read_header(&mut self.stream).map(Some)
        }
    }

    fn control(&mut self, opcode: Opcode, payload: &[u8], pause: bool) -> Result<bool, WsError> {
        // RFC 6455 requires pongs even after the client's own close.
        if opcode == Opcode::Ping {
            self.write(Opcode::Pong, payload)?;
        }
        if pause {
            self.leading += 1;
        }
        Ok(pause && self.leading < self.limits.max_frames)
    }

    fn receive_close(&mut self, payload: &[u8]) -> Result<Message, WsError> {
        let code = close_code(payload)?;
        if !self.sent_close {
            let echo = code.map(u16::to_be_bytes);
            self.answer_close(echo.as_ref().map_or(&[], |code| &code[..]))?;
        }
        self.sent_close = true;
        self.closed = true;
        Ok(Message::Close(code))
    }

    // The peer may have hung up. Ignore a transport failure, but
    // preserve a failed local draw so callers can stop retrying.
    fn answer_close(&mut self, payload: &[u8]) -> Result<(), WsError> {
        match self.write(Opcode::Close, payload) {
            Err(WsError::Entropy) => Err(WsError::Entropy),
            _ => Ok(()),
        }
    }

    /// `fail` fails the connection (RFC 6455 section 7.1.7). A protocol error first sends a close
    /// frame with its status code, if no close frame went out yet.
    fn fail(&mut self, error: &WsError) -> Result<(), WsError> {
        if let Some(code) = error.close_code() {
            if !self.sent_close {
                self.answer_close(&code.to_be_bytes())?;
            }
        }
        self.sent_close = true;
        self.closed = true;
        Ok(())
    }
}

impl<S, R> fmt::Debug for WebSocket<S, R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebSocket")
            .field("limits", &self.limits)
            .field("sent_close", &self.sent_close)
            .field("closed", &self.closed)
            .finish_non_exhaustive()
    }
}
