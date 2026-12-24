use crate::transport::{remaining, IoTimer, Stop, Tcp, Wire};
use crate::{Endpoint, Error};
use ofw_nostr::{relay::MAX_FRAME, Text};
use ofw_tls::TlsConfig;
use ofw_ws::{Limits, Message, WebSocket, WsError};
use std::time::{Duration, Instant};

/// Section 10 gives the whole connection two seconds.
pub const CONNECT_LIMIT: Duration = Duration::from_secs(2);
pub(crate) const CLOSE_LIMIT: Duration = Duration::from_millis(200);
const NORMAL_CLOSE: u16 = 1000;
const UNSUPPORTED_DATA: u16 = 1003;

/// One verified relay connection. Any failed operation ends the connection.
pub struct Connection(Socket<()>);

pub(crate) struct Socket<W> {
    socket: Option<WebSocket<Wire<W>>>,
}

/// Complete TCP, TLS and the WebSocket upgrade before the earlier of
/// `deadline` and the history connection limit.
pub fn connect(endpoint: &Endpoint, deadline: Instant) -> Result<Connection, Error> {
    connect_until(endpoint, deadline, None, ()).map(Connection)
}

pub(crate) fn connect_until<W: IoTimer>(
    endpoint: &Endpoint,
    deadline: Instant,
    stop: Option<Stop>,
    timer: W,
) -> Result<Socket<W>, Error> {
    connect_with_backend(endpoint, deadline, stop, timer, cfg!(target_os = "macos"))
}

fn connect_with_backend<W: IoTimer>(
    endpoint: &Endpoint,
    deadline: Instant,
    stop: Option<Stop>,
    timer: W,
    tls_available: bool,
) -> Result<Socket<W>, Error> {
    // A TCP failure must not hide a permanent lack of TLS from the pool.
    if !tls_available {
        return Err(Error::Unsupported);
    }
    let end = deadline.min(Instant::now() + CONNECT_LIMIT);
    let result = open(endpoint, end, stop, timer);
    if matches!(result, Err(Error::Entropy)) {
        return result;
    }
    if Instant::now() >= end || matches!(result, Err(Error::TimedOut)) {
        Err(Error::Unreachable)
    } else {
        result
    }
}

fn open<W: IoTimer>(
    endpoint: &Endpoint,
    deadline: Instant,
    stop: Option<Stop>,
    timer: W,
) -> Result<Socket<W>, Error> {
    let tcp = Tcp::open(endpoint.addr, deadline, stop, timer)?;
    let url = &endpoint.url;
    let config = TlsConfig::new(url.server_name().clone(), endpoint.policy());
    let stream = ofw_tls::connect(tcp, config)?;
    remaining(deadline)?;
    let limits = Limits {
        max_frame: MAX_FRAME,
        max_message: MAX_FRAME,
        ..Limits::default()
    };
    let socket = ofw_ws::connect(Wire(stream), url.host(), url.path(), limits)?;
    Ok(Socket {
        socket: Some(socket),
    })
}

impl Connection {
    /// Send a single text message. The caller supplies the absolute deadline.
    pub fn send(&mut self, frame: &Text, deadline: Instant) -> Result<(), Error> {
        self.0.send(frame, deadline)
    }

    /// Read one text message, including any intervening control frames.
    pub fn read(&mut self, deadline: Instant) -> Result<Text, Error> {
        let msg = self.0.perform(deadline, WebSocket::read)?;
        self.0.text(msg, deadline)
    }

    /// Send a normal WebSocket close. The close and best-effort TLS alert
    /// share at most 200 ms, ending no later than the supplied deadline.
    pub fn close(self, deadline: Instant) -> Result<(), Error> {
        self.0.close(deadline)
    }
}

// A leading control frame consumes input but returns no text.
pub(crate) struct Poll {
    pub(crate) empty: bool,
    pub(crate) frame: Option<Text>,
}

impl<W: IoTimer> Socket<W> {
    pub(crate) fn poll(&mut self, deadline: Instant, idle: Instant) -> Result<Poll, Error> {
        let mut socket = self.socket.take().ok_or(Error::Closed)?;
        socket.get_ref().until(deadline);
        socket.get_ref().poll_until(idle.min(deadline));
        let message = socket.read_step()?;
        // A complete message or control frame leaves the socket aligned.
        // Session expiry runs before delivery, even if the last read finished late.
        let empty = socket.get_ref().finish_poll()?;
        self.socket = Some(socket);
        let frame = message.map(|msg| self.text(msg, deadline)).transpose()?;
        Ok(Poll { empty, frame })
    }

    pub(crate) fn send(&mut self, frame: &Text, deadline: Instant) -> Result<(), Error> {
        self.perform(deadline, |socket| {
            if frame.len() > MAX_FRAME {
                return Err(WsError::TooLarge);
            }
            socket.send_text(frame)
        })
    }

    fn text(&mut self, msg: Message, deadline: Instant) -> Result<Text, Error> {
        match msg {
            Message::Text(s) => Ok(s.into()),
            Message::Binary(_) => {
                let close = self.perform(deadline, |socket| socket.close(UNSUPPORTED_DATA));
                self.socket = None;
                match close {
                    Err(Error::Entropy) => Err(Error::Entropy),
                    _ => Err(Error::Binary),
                }
            }
            Message::Close(_) => {
                self.socket = None;
                Err(Error::Closed)
            }
        }
    }

    pub(crate) fn close(mut self, deadline: Instant) -> Result<(), Error> {
        let end = deadline.min(Instant::now() + CLOSE_LIMIT);
        self.perform(end, |socket| {
            socket.get_ref().closing();
            socket.close(NORMAL_CLOSE)
        })
    }

    fn perform<T>(
        &mut self,
        deadline: Instant,
        op: impl FnOnce(&mut WebSocket<Wire<W>>) -> Result<T, WsError>,
    ) -> Result<T, Error> {
        let mut socket = self.socket.take().ok_or(Error::Closed)?;
        socket.get_ref().until(deadline);
        let value = within(deadline, || op(&mut socket))?;
        self.socket = Some(socket);
        Ok(value)
    }
}

fn within<T>(deadline: Instant, op: impl FnOnce() -> Result<T, WsError>) -> Result<T, Error> {
    remaining(deadline)?;
    // Wire checks every blocking call. Keep a completed result even when
    // echoing a peer close used up the rest of the budget.
    op().map_err(Error::from)
}

#[cfg(test)]
mod tests;
