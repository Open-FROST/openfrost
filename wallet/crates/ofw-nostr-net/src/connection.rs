use crate::transport::{remaining, Stop, Tcp, Wire};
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
pub struct Connection {
    socket: Option<WebSocket<Wire>>,
}

/// Complete TCP, TLS and the WebSocket upgrade before the earlier of
/// `deadline` and the history connection limit.
pub fn connect(endpoint: &Endpoint, deadline: Instant) -> Result<Connection, Error> {
    connect_until(endpoint, deadline, None)
}

pub(crate) fn connect_until(
    endpoint: &Endpoint,
    deadline: Instant,
    stop: Option<Stop>,
) -> Result<Connection, Error> {
    let end = deadline.min(Instant::now() + CONNECT_LIMIT);
    let result = open(endpoint, end, stop);
    if Instant::now() >= end || matches!(result, Err(Error::TimedOut)) {
        Err(Error::Unreachable)
    } else {
        result
    }
}

fn open(endpoint: &Endpoint, deadline: Instant, stop: Option<Stop>) -> Result<Connection, Error> {
    let tcp = Tcp::open(endpoint.addr, deadline, stop)?;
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
    Ok(Connection {
        socket: Some(socket),
    })
}

impl Connection {
    pub(crate) fn poll(&mut self, deadline: Instant, idle: Instant) -> Result<Option<Text>, Error> {
        let mut socket = self.socket.take().ok_or(Error::Closed)?;
        socket.get_ref().until(deadline);
        socket.get_ref().poll_until(idle.min(deadline));
        let message = socket.read_step()?;
        // Silence at a session deadline lets the caller expire its request.
        // A partial TLS record or message must never get a new budget.
        if !socket.get_ref().was_idle() {
            remaining(deadline)?;
        }
        self.socket = Some(socket);
        message.map(|msg| self.text(msg, deadline)).transpose()
    }

    /// Send a single text message. The caller supplies the absolute deadline.
    pub fn send(&mut self, frame: &Text, deadline: Instant) -> Result<(), Error> {
        self.perform(deadline, |socket| {
            if frame.len() > MAX_FRAME {
                return Err(WsError::TooLarge);
            }
            socket.send_text(frame)
        })
    }

    /// Read one text message, including any intervening control frames.
    pub fn read(&mut self, deadline: Instant) -> Result<Text, Error> {
        let msg = self.perform(deadline, WebSocket::read)?;
        self.text(msg, deadline)
    }

    fn text(&mut self, msg: Message, deadline: Instant) -> Result<Text, Error> {
        match msg {
            Message::Text(s) => Ok(s.into()),
            Message::Binary(_) => {
                let _ = self.perform(deadline, |socket| socket.close(UNSUPPORTED_DATA));
                self.socket = None;
                Err(Error::Binary)
            }
            Message::Close(_) => {
                self.socket = None;
                Err(Error::Closed)
            }
        }
    }

    /// Send a normal WebSocket close. The close and best-effort TLS alert
    /// share at most 200 ms, ending no later than the supplied deadline.
    pub fn close(mut self, deadline: Instant) -> Result<(), Error> {
        let end = deadline.min(Instant::now() + CLOSE_LIMIT);
        self.perform(end, |socket| {
            socket.get_ref().closing();
            socket.close(NORMAL_CLOSE)
        })
    }

    fn perform<T>(
        &mut self,
        deadline: Instant,
        op: impl FnOnce(&mut WebSocket<Wire>) -> Result<T, WsError>,
    ) -> Result<T, Error> {
        let mut socket = self.socket.take().ok_or(Error::Closed)?;
        socket.get_ref().until(deadline);
        remaining(deadline)?;
        let value = op(&mut socket)?;
        remaining(deadline)?;
        self.socket = Some(socket);
        Ok(value)
    }
}
