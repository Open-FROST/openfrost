//! Deterministic chunked in-memory mock stream shared by offline framing tests.

#![forbid(unsafe_code)]
#![allow(dead_code)]

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use ofw_electrum::{ElectrumClient, ElectrumLimits, ScriptHash, StatusHash, StreamTimeout};

/// Standard `server.version` v1.4 success line for mock server scripts.
pub const VERSION_OK: &str = r#"{"jsonrpc":"2.0","id":1,"result":["Fulcrum 1.9","1.4"]}"#;

/// Standard `server.version` v1.4.2 success line for mock server scripts using `unsubscribe`.
pub const VERSION_142: &str = r#"{"jsonrpc":"2.0","id":1,"result":["Fulcrum 1.9","1.4.2"]}"#;

pub enum ReadEvent {
    Bytes(Vec<u8>),
    Timeout,
}

/// Deterministic chunked byte stream releasing each turn's replies only after a client request.
pub struct MockStream {
    ready: VecDeque<ReadEvent>,
    turns: VecDeque<Vec<ReadEvent>>,
    chunk_size: usize,
    written: Vec<u8>,
    bytes_read: Arc<AtomicUsize>,
    pub read_timeouts_set: usize,
    pub write_timeouts_set: usize,
}

impl MockStream {
    pub fn new(chunk_size: usize) -> Self {
        Self {
            ready: VecDeque::new(),
            turns: VecDeque::new(),
            chunk_size: chunk_size.max(1),
            written: Vec::new(),
            bytes_read: Arc::new(AtomicUsize::new(0)),
            read_timeouts_set: 0,
            write_timeouts_set: 0,
        }
    }

    pub fn bytes_read_counter(&self) -> Arc<AtomicUsize> {
        Arc::clone(&self.bytes_read)
    }

    pub fn push_turn(&mut self, lines: &[&str]) {
        let mut group = Vec::with_capacity(lines.len());
        for line in lines {
            let mut bytes = line.as_bytes().to_vec();
            bytes.push(b'\n');
            group.push(ReadEvent::Bytes(bytes));
        }
        self.turns.push_back(group);
    }

    pub fn push_turn_events(&mut self, events: Vec<ReadEvent>) {
        self.turns.push_back(events);
    }

    pub fn line_event(line: &str) -> ReadEvent {
        let mut bytes = line.as_bytes().to_vec();
        bytes.push(b'\n');
        ReadEvent::Bytes(bytes)
    }

    pub fn written_text(&self) -> String {
        String::from_utf8(self.written.clone()).expect("UTF-8 JSON requests")
    }
}

impl Read for MockStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.ready.front_mut() {
                None => return Ok(0),
                Some(ReadEvent::Timeout) => {
                    self.ready.pop_front();
                    return Err(io::Error::from(io::ErrorKind::WouldBlock));
                }
                Some(ReadEvent::Bytes(data)) => {
                    if data.is_empty() {
                        self.ready.pop_front();
                        continue;
                    }
                    let take = data.len().min(buf.len()).min(self.chunk_size);
                    buf[..take].copy_from_slice(&data[..take]);
                    data.drain(..take);
                    self.bytes_read.fetch_add(take, Ordering::SeqCst);
                    return Ok(take);
                }
            }
        }
    }
}

impl Write for MockStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.written.extend_from_slice(buf);
        for &byte in buf {
            if byte == b'\n' {
                if let Some(group) = self.turns.pop_front() {
                    self.ready.extend(group);
                }
            }
        }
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
