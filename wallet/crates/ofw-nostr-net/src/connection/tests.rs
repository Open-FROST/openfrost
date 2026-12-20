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
