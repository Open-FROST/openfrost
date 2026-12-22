//! This module reads and writes frames, as RFC 6455 section 5.2 lays them out.

use std::io::{self, Read, Write};

use crate::WsError;

/// This bit marks a message's last frame.
const FIN: u8 = 0x80;
/// These bits are RSV1 to RSV3, which only an extension may set. The client agrees to none.
const RESERVED: u8 = 0x70;
/// These bits hold the frame's opcode.
const OPCODE: u8 = 0x0f;
/// This bit marks a masked payload, which every client frame has and no server frame may have.
const MASKED: u8 = 0x80;
/// These bits hold the 7-bit payload length.
const SHORT_LENGTH: u8 = 0x7f;
/// A 7-bit length up to this value is the payload's length.
const MAX_SHORT_LENGTH: u8 = 125;
/// This 7-bit length says a 16-bit length follows.
const LENGTH_16: u8 = 126;
/// This 7-bit length says a 64-bit length follows.
const LENGTH_64: u8 = 127;
/// A control frame's payload holds at most 125 bytes (RFC 6455 section 5.5).
const MAX_CONTROL_PAYLOAD: u8 = 125;
/// The first byte, the 7-bit length, a 64-bit length and the mask make the longest header.
const MAX_HEADER: usize = 14;
/// A payload is read at most this many bytes at a time, so its buffer grows only as its bytes
/// arrive, and a header that claims a long payload costs one step until more bytes come.
const READ_STEP: usize = 64 * 1024;

/// This is a frame's kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Opcode {
    Continuation,
    Text,
    Binary,
    Close,
    Ping,
    Pong,
}

impl Opcode {
    fn from_bits(bits: u8) -> Result<Self, WsError> {
        match bits {
            0x0 => Ok(Self::Continuation),
            0x1 => Ok(Self::Text),
            0x2 => Ok(Self::Binary),
            0x8 => Ok(Self::Close),
            0x9 => Ok(Self::Ping),
            0xa => Ok(Self::Pong),
            _ => Err(WsError::ReservedOpcode),
        }
    }

    fn bits(self) -> u8 {
        match self {
            Self::Continuation => 0x0,
            Self::Text => 0x1,
            Self::Binary => 0x2,
            Self::Close => 0x8,
            Self::Ping => 0x9,
            Self::Pong => 0xa,
        }
    }

    pub(crate) fn is_control(self) -> bool {
        matches!(self, Self::Close | Self::Ping | Self::Pong)
    }
}

/// This is one frame's header from the server, checked but for its length.
pub(crate) struct Header {
    pub(crate) fin: bool,
    pub(crate) opcode: Opcode,
    pub(crate) length: u64,
}

/// `read_header` reads one frame's header from the server, and checks every rule a header alone
/// can break. The caller checks the length against its limits before it reads the payload.
pub(crate) fn read_header<R: Read>(stream: &mut R) -> Result<Header, WsError> {
    let (fin, opcode, short) = read_head(stream)?;
    let length = read_length(stream, short)?;
    Ok(Header {
        fin,
        opcode,
        length,
    })
}

/// `read_head` reads a frame's first two bytes, and checks them before the rest of the length.
/// It gives the FIN bit, the opcode and the 7-bit length.
fn read_head<R: Read>(stream: &mut R) -> Result<(bool, Opcode, u8), WsError> {
    let mut head = [0; 2];
    read_exact(stream, &mut head)?;
    if head[0] & RESERVED != 0 {
        return Err(WsError::ReservedBits);
    }
    let opcode = Opcode::from_bits(head[0] & OPCODE)?;
    if head[1] & MASKED != 0 {
        return Err(WsError::MaskedFromServer);
    }
    let (fin, short) = (head[0] & FIN != 0, head[1] & SHORT_LENGTH);
    if opcode.is_control() && !fin {
        return Err(WsError::BadFragment);
    }
    if opcode.is_control() && short > MAX_CONTROL_PAYLOAD {
        return Err(WsError::ControlTooLong);
    }
    Ok((fin, opcode, short))
}

/// `read_payload` reads a payload of `length` bytes, one step at a time, once `length` passes
/// `limit`.
pub(crate) fn read_payload<R: Read>(
    stream: &mut R,
    length: u64,
    limit: usize,
) -> Result<Vec<u8>, WsError> {
    let length = usize::try_from(length)
        .ok()
        .filter(|&length| length <= limit)
        .ok_or(WsError::TooLarge)?;
    let mut payload = Vec::new();
    while payload.len() < length {
        let start = payload.len();
        let end = length.min(start.saturating_add(READ_STEP));
        reserve_within(&mut payload, end, length)?;
        payload.resize(end, 0);
        read_exact(stream, &mut payload[start..])?;
    }
    Ok(payload)
}

/// `reserve_within` makes room for `needed` bytes in `buffer`. The buffer doubles when it grows,
/// like a `Vec`, but never grows past `ceiling`, so a buffer stays within its limit.
pub(crate) fn reserve_within(
    buffer: &mut Vec<u8>,
    needed: usize,
    ceiling: usize,
) -> Result<(), WsError> {
    if needed > ceiling {
        return Err(WsError::TooLarge);
    }
    if needed > buffer.capacity() {
        let grown = buffer.capacity().saturating_mul(2).clamp(needed, ceiling);
        let more = grown - buffer.len();
        let failed = |_| WsError::Io(io::ErrorKind::OutOfMemory.into());
        buffer.try_reserve_exact(more).map_err(failed)?;
    }
    Ok(())
}

/// `read_length` reads the rest of a payload length, which RFC 6455 says must take the fewest
/// bytes the length allows.
fn read_length<R: Read>(stream: &mut R, short: u8) -> Result<u64, WsError> {
    match short {
        LENGTH_16 => {
            let mut bytes = [0; 2];
            read_exact(stream, &mut bytes)?;
            let length = u16::from_be_bytes(bytes);
            if length <= u16::from(MAX_SHORT_LENGTH) {
                return Err(WsError::BadLength);
            }
            Ok(u64::from(length))
        }
        LENGTH_64 => {
            let mut bytes = [0; 8];
            read_exact(stream, &mut bytes)?;
            let length = u64::from_be_bytes(bytes);
            // The top bit must be clear, and a length that fits 16 bits must use 16 bits.
            if length >> 63 != 0 || length <= u64::from(u16::MAX) {
                return Err(WsError::BadLength);
            }
            Ok(length)
        }
        short => Ok(u64::from(short)),
    }
}

/// `write_frame` sends `payload` as one final frame, masked with a fresh random key.
pub(crate) fn write_frame<W: Write>(
    stream: &mut W,
    opcode: Opcode,
    payload: &[u8],
    random: &mut impl FnMut(&mut [u8]) -> io::Result<()>,
) -> Result<(), WsError> {
    const MASK_BYTES: usize = 4;
    let mut mask = [0; MASK_BYTES];
    random(&mut mask).map_err(|_| WsError::Entropy)?;
    let mut frame = Vec::with_capacity(MAX_HEADER + payload.len());
    frame.push(FIN | opcode.bits());
    push_length(&mut frame, payload.len());
    frame.extend(mask);
    let masked = payload.iter().zip(mask.iter().cycle());
    frame.extend(masked.map(|(byte, key)| byte ^ key));
    stream.write_all(&frame).map_err(WsError::Io)?;
    stream.flush().map_err(WsError::Io)
}

/// `push_length` adds a masked frame's payload length, in the fewest bytes the length allows.
fn push_length(frame: &mut Vec<u8>, length: usize) {
    match (u8::try_from(length), u16::try_from(length)) {
        (Ok(short), _) if short <= MAX_SHORT_LENGTH => frame.push(MASKED | short),
        (_, Ok(length)) => {
            frame.push(MASKED | LENGTH_16);
            frame.extend(length.to_be_bytes());
        }
        _ => {
            frame.push(MASKED | LENGTH_64);
            frame.extend((length as u64).to_be_bytes());
        }
    }
}

/// `read_exact` fills `buf` from the stream, and names a stream that ends first.
pub(crate) fn read_exact<R: Read>(stream: &mut R, buf: &mut [u8]) -> Result<(), WsError> {
    stream.read_exact(buf).map_err(|error| match error.kind() {
        io::ErrorKind::UnexpectedEof => WsError::UnexpectedEof,
        _ => WsError::Io(error),
    })
}

/// Only the very first byte can time out without losing alignment.
pub(crate) fn step_header<R: Read>(stream: &mut R) -> Result<Option<Header>, WsError> {
    let mut first = [0];
    match read_exact(stream, &mut first) {
        Ok(()) => read_header(&mut first.as_slice().chain(stream)).map(Some),
        Err(WsError::Io(e))
            if matches!(
                e.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
            ) =>
        {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}
