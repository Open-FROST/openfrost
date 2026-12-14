//! Unit tests for SecureTransport I/O callback buffer init and byte-count bounds.

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use crate::mac_bridge::OwnedBridge;
use crate::mac_io::{ssl_read_cb, ssl_write_cb, ERR_SEC_IO, ERR_SSL_INTERNAL};

struct ZeroCheckReader(bool);

impl Read for ZeroCheckReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0 = buf.iter().all(|&b| b == 0);
        buf.fill(0x55);
        Ok(buf.len())
    }
}

struct OverReportingStream(usize);

impl Read for OverReportingStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0 += 1;
        if self.0 == 1 {
            buf[..3].copy_from_slice(&[1, 2, 3]);
            return Ok(3);
        }
        Ok(buf.len() + 1)
    }
}

impl Write for OverReportingStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0 += 1;
        Ok(if self.0 == 1 { 4 } else { buf.len() + 5 })
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn ssl_read_cb_zero_initializes_output_buffer_before_read() {
    let bridge = OwnedBridge::with_deadline(ZeroCheckReader(false), None);
    let mut raw = [0xA5u8; 16];
    let mut len = raw.len();
    // SAFETY: `bridge` is live, `raw` has 16 writable bytes and `len` is valid.
    let status = unsafe {
        ssl_read_cb::<ZeroCheckReader>(bridge.as_conn_ptr(), raw.as_mut_ptr().cast(), &mut len)
    };
    assert_eq!((status, len), (0, 16));
    assert!(bridge.stream_ref().0);
    assert_eq!(raw, [0x55u8; 16]);
}

#[test]
fn ssl_read_cb_rejects_over_reporting_reader_preserving_progress() {
    let mut bridge = OwnedBridge::with_deadline(OverReportingStream(0), None);
    let mut buf = [0u8; 8];
    let mut len = buf.len();
    // SAFETY: `bridge` is live, `buf` has 8 writable bytes and `len` is valid.
    let status = unsafe {
        ssl_read_cb::<OverReportingStream>(bridge.as_conn_ptr(), buf.as_mut_ptr().cast(), &mut len)
    };
    assert_eq!((status, len), (ERR_SEC_IO, 3));
    assert_eq!(
        bridge.take_error().unwrap().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn ssl_write_cb_rejects_over_reporting_writer_and_oversized_length() {
    let mut bridge = OwnedBridge::with_deadline(OverReportingStream(0), None);
    let buf = [9u8; 8];
    let mut len = buf.len();
    // SAFETY: `bridge` is live, `buf` has 8 readable bytes and `len` is valid.
    let status = unsafe {
        ssl_write_cb::<OverReportingStream>(bridge.as_conn_ptr(), buf.as_ptr().cast(), &mut len)
    };
    assert_eq!((status, len), (ERR_SEC_IO, 4));
    assert_eq!(
        bridge.take_error().unwrap().kind(),
        io::ErrorKind::InvalidData
    );

    let mut huge = (isize::MAX as usize) + 1;
    // SAFETY: `bridge` is live, `buf` is non-null and `ssl_write_cb` rejects `huge` before slicing.
    let bad = unsafe {
        ssl_write_cb::<OverReportingStream>(bridge.as_conn_ptr(), buf.as_ptr().cast(), &mut huge)
    };
    assert_eq!((bad, huge), (ERR_SSL_INTERNAL, 0));
}

#[test]
fn apply_tcp_handshake_timeout_preserves_subsecond_read_and_write_timeouts() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (_peer, _) = listener.accept().unwrap();
    let remaining = Duration::from_millis(840);
    crate::apply_tcp_handshake_timeout(&mut client, remaining).unwrap();
    assert_eq!(client.read_timeout().unwrap(), Some(remaining));
    assert_eq!(client.write_timeout().unwrap(), Some(remaining));
}
