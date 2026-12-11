//! Deterministic chunked in-memory mock stream shared by offline framing tests.

#![forbid(unsafe_code)]
#![allow(dead_code)]

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::time::Duration;

use ofw_electrum::{ElectrumClient, ElectrumLimits, ScriptHash, StatusHash, StreamTimeout};

/// Standard `server.version` v1.4 success line for mock server scripts.
pub const VERSION_OK: &str = r#"{"jsonrpc":"2.0","id":1,"result":["Fulcrum 1.9","1.4"]}"#;

enum ReadEvent {
    Bytes(Vec<u8>),
    Timeout,
}

/// Deterministic in-memory byte stream with configurable read chunk size and scripted timeouts.
pub struct MockStream {
    events: VecDeque<ReadEvent>,
    chunk_size: usize,
    written: Vec<u8>,
    pub bytes_read: usize,
    pub read_timeouts_set: usize,
    pub write_timeouts_set: usize,
}

impl MockStream {
    pub fn new(chunk_size: usize) -> Self {
        Self {
            events: VecDeque::new(),
            chunk_size: chunk_size.max(1),
            written: Vec::new(),
            bytes_read: 0,
            read_timeouts_set: 0,
            write_timeouts_set: 0,
        }
    }

    pub fn push_line(&mut self, line: &str) {
        let mut bytes = line.as_bytes().to_vec();
        bytes.push(b'\n');
        self.events.push_back(ReadEvent::Bytes(bytes));
    }

    pub fn push_lines(&mut self, lines: &[&str]) {
        for line in lines {
            self.push_line(line);
        }
    }

    pub fn push_raw(&mut self, bytes: Vec<u8>) {
        self.events.push_back(ReadEvent::Bytes(bytes));
    }

    pub fn push_timeout(&mut self) {
        self.events.push_back(ReadEvent::Timeout);
    }

    pub fn written_text(&self) -> String {
        String::from_utf8(self.written.clone()).expect("UTF-8 JSON requests")
    }
}

impl Read for MockStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.events.front_mut() {
                None => return Ok(0),
                Some(ReadEvent::Timeout) => {
                    self.events.pop_front();
                    return Err(io::Error::from(io::ErrorKind::WouldBlock));
                }
                Some(ReadEvent::Bytes(data)) => {
                    if data.is_empty() {
                        self.events.pop_front();
                        continue;
                    }
                    let take = data.len().min(buf.len()).min(self.chunk_size);
                    buf[..take].copy_from_slice(&data[..take]);
                    data.drain(..take);
                    self.bytes_read += take;
                    return Ok(take);
                }
            }
        }
    }
}

impl Write for MockStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.written.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl StreamTimeout for MockStream {
    fn set_read_timeout(&mut self, _timeout: Option<Duration>) -> io::Result<()> {
        self.read_timeouts_set += 1;
        Ok(())
    }

    fn set_write_timeout(&mut self, _timeout: Option<Duration>) -> io::Result<()> {
        self.write_timeouts_set += 1;
        Ok(())
    }
}

pub fn test_sh(tag: u8) -> ScriptHash {
    ScriptHash::from_script(&[0x00, 0x14, tag])
}

pub fn sh_push(sh: ScriptHash, status: Option<StatusHash>) -> String {
    let val = match status {
        Some(st) => format!(r#""{}""#, st.to_hex()),
        None => "null".to_owned(),
    };
    format!(
        r#"{{"jsonrpc":"2.0","method":"blockchain.scripthash.subscribe","params":["{}",{val}]}}"#,
        sh.to_hex()
    )
}

pub fn hdr_push(height: u64, fill: u8) -> String {
    let hex = format!("{fill:02x}").repeat(80);
    format!(
        r#"{{"jsonrpc":"2.0","method":"blockchain.headers.subscribe","params":[{{"height":{height},"hex":"{hex}"}}]}}"#
    )
}

pub fn connect_with(stream: MockStream, limits: ElectrumLimits) -> ElectrumClient<MockStream> {
    ElectrumClient::from_stream(stream, Duration::from_secs(2), limits).unwrap()
}
