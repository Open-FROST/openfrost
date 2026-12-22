use super::*;
use std::io::{self, Read, Write};

struct LateEcho {
    incoming: &'static [u8],
    deadline: Instant,
}

impl Read for LateEcho {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        self.incoming.read(dst)
    }
}

impl Write for LateEcho {
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        std::thread::sleep(self.deadline.saturating_duration_since(Instant::now()));
        Err(io::ErrorKind::TimedOut.into())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn peer_close_survives_an_echo_timeout() {
    let deadline = Instant::now() + Duration::from_millis(50);
    let stream = LateEcho {
        incoming: &[0x88, 0],
        deadline,
    };
    let mut ws = WebSocket::from_upgraded(stream, Limits::default());
    let result = within(deadline, || ws.read());
    assert!(matches!(result, Ok(Message::Close(None))), "{result:?}");
    assert!(matches!(ws.read(), Err(WsError::Closed)));
}

#[test]
fn missing_backend_precedes_tcp_even_if_the_peer_is_listening() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let endpoint = crate::RelayUrl::parse(&format!("wss://{addr}"))
        .unwrap()
        .resolve(addr.ip())
        .unwrap();
    let end = Instant::now() + Duration::from_millis(100);
    let result = connect_with_backend(&endpoint, end, None, (), false);
    assert!(
        matches!(result, Err(Error::Unsupported)),
        "{:?}",
        result.err()
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    assert!(matches!(
        connect_with_backend(&endpoint, Instant::now(), None, (), false),
        Err(Error::Unsupported)
    ));
}
