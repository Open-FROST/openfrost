use crate::frame::{reserve_within, Header, Opcode};
use crate::{Limits, Message, WsError};

/// `payload_limit` checks that a frame belongs where it comes, a continuation inside a message
/// and a new message outside one, before a byte of its payload is read. It gives the longest
/// payload the frame may have, within `max_frame` and the room left in the message.
pub(super) fn payload_limit(
    header: &Header,
    started: Option<&(Opcode, Vec<u8>)>,
    limits: Limits,
) -> Result<usize, WsError> {
    match (header.opcode, started) {
        (Opcode::Continuation, None) | (Opcode::Text | Opcode::Binary, Some(_)) => {
            Err(WsError::BadFragment)
        }
        (opcode, _) if opcode.is_control() => Ok(limits.max_frame),
        (_, started) => {
            let buffered = started.map_or(0, |(_, data)| data.len());
            Ok(limits
                .max_frame
                .min(limits.max_message.saturating_sub(buffered)))
        }
    }
}

/// `append` adds a frame's payload to a message's data, whose buffer never grows past
/// `max_message`.
pub(super) fn append(
    data: &mut Vec<u8>,
    payload: Vec<u8>,
    max_message: usize,
) -> Result<(), WsError> {
    if data.is_empty() && payload.len() <= max_message {
        *data = payload;
        return Ok(());
    }
    reserve_within(data, data.len() + payload.len(), max_message)?;
    data.extend_from_slice(&payload);
    Ok(())
}

/// `finish` turns a whole message's data into a message.
pub(super) fn finish(kind: Opcode, data: Vec<u8>) -> Result<Message, WsError> {
    match kind {
        Opcode::Text => String::from_utf8(data)
            .map(Message::Text)
            .map_err(|_| WsError::InvalidUtf8),
        _ => Ok(Message::Binary(data)),
    }
}

/// `close_code` reads a close frame's payload: nothing, or a status code and a UTF-8 reason.
pub(super) fn close_code(payload: &[u8]) -> Result<Option<u16>, WsError> {
    match payload {
        [] => Ok(None),
        [_] => Err(WsError::BadClose),
        [high, low, reason @ ..] => {
            let code = u16::from_be_bytes([*high, *low]);
            if !is_sendable(code) {
                return Err(WsError::BadClose);
            }
            std::str::from_utf8(reason).map_err(|_| WsError::InvalidUtf8)?;
            Ok(Some(code))
        }
    }
}

/// `is_sendable` says whether an endpoint may put `code` in a close frame. RFC 6455 section 7.4
/// and IANA's registry define 1000 to 1003 and 1007 to 1014, and leave 3000 to 4999 to libraries
/// and apps. 1004 is reserved, 1005, 1006 and 1015 must never be sent, and the rest are reserved.
pub(super) fn is_sendable(code: u16) -> bool {
    matches!(code, 1000..=1003 | 1007..=1014 | 3000..=4999)
}
