//! This fuzz target drives `ofw_qr::ur::UrDecoder` in two modes chosen by the first input byte.
//! Mode 0 splits raw bytes on newlines into UR parts, checks for panics and checks payload bounds.
//! Mode 1 encodes a fuzz payload with `UrEncoder` and generates up to three passes of parts.
//! It drops, repeats, reorders and optionally alters one byte of one part. It can also interleave
//! parts of a second message, so the switch rule runs. Then it feeds the stream to `UrDecoder`.
//! Every completed payload must match one of the two payloads.

#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use ofw_qr::ur::{Received, UrDecoder, UrEncoder, UrType, MAX_PAYLOAD_LEN, MIN_FRAGMENT_LEN};

const MAX_STRUCTURED_PAYLOAD: usize = 4_096;
const MAX_STRUCTURED_FRAGMENT_LEN: usize = 255;
const MAX_STREAM_OPS: usize = 128;
const FOREIGN_TAIL: u8 = 0xA5;

fn next_u8(cursor: &mut &[u8]) -> Option<u8> {
    let (&byte, rest) = cursor.split_first()?;
    *cursor = rest;
    Some(byte)
}

fn next_u16(cursor: &mut &[u8]) -> Option<u16> {
    let (head, rest) = cursor.split_at_checked(2)?;
    *cursor = rest;
    Some(u16::from_le_bytes([head[0], head[1]]))
}

fn fuzz_raw_parts(data: &[u8]) {
    let mut decoder = UrDecoder::new();
    for part in data.split(|&byte| byte == b'\n') {
        if let Ok(Received::Complete(message)) = decoder.receive(part) {
            assert!(!message.payload.is_empty());
            assert!(message.payload.len() <= MAX_PAYLOAD_LEN);
        }
    }
}

fn apply_bulk_transform(
    selector: u8,
    frag_count: usize,
    stream: &mut Vec<Vec<u8>>,
    ops: &mut &[u8],
) {
    match (selector >> 4) & 3 {
        // Drop the initial pure parts so decoding must peel mixed fountain parts.
        1 if stream.len() > frag_count => {
            stream.drain(..frag_count);
        }
        2 => {
            if let Some(mask) = next_u8(ops) {
                let mut idx = 0usize;
                stream.retain(|_| {
                    let keep = ((mask >> (idx % 8)) & 1) == 0;
                    idx += 1;
                    keep
                });
            }
        }
        3 => stream.reverse(),
        _ => {}
    }
}

fn apply_stream_ops(stream: &mut Vec<Vec<u8>>, max_stream_len: usize, ops: &mut &[u8]) {
    for _ in 0..MAX_STREAM_OPS {
        let Some(op) = next_u8(ops) else {
            break;
        };
        let Some(arg) = next_u16(ops) else {
            break;
        };
        if stream.is_empty() {
            break;
        }
        match op & 3 {
            0 => {
                let idx = usize::from(arg) % stream.len();
                stream.remove(idx);
            }
            1 => {
                if stream.len() < max_stream_len {
                    let idx = usize::from(arg) % stream.len();
                    let copy = stream[idx].clone();
                    if (op >> 2) & 1 == 0 {
                        stream.insert(idx, copy);
                    } else {
                        stream.push(copy);
                    }
                }
            }
            2 => {
                let arg2 = next_u16(ops).unwrap_or(0);
                let a = usize::from(arg) % stream.len();
                let b = usize::from(arg2) % stream.len();
                stream.swap(a, b);
            }
            _ => {
                let shift = usize::from(arg) % stream.len();
                stream.rotate_left(shift);
            }
        }
    }
}

/// Inserts parts of a second message at fuzz-chosen places, so the decoder's switch rule and its
/// `OtherMessage` path run. The second payload is one byte longer, so its identity always differs.
fn interleave_foreign(
    ur_type: UrType,
    payload: &[u8],
    max_fragment_len: usize,
    stream: &mut Vec<Vec<u8>>,
    ops: &mut &[u8],
) -> Option<Vec<u8>> {
    let mut other: Vec<u8> = payload.iter().rev().copied().collect();
    other.push(FOREIGN_TAIL);
    let mut encoder = UrEncoder::new(ur_type, &other, max_fragment_len).ok()?;
    let count = next_u8(ops).map_or(0, usize::from);
    for _ in 0..count {
        let at = next_u16(ops).map_or(stream.len(), usize::from) % (stream.len() + 1);
        stream.insert(at, encoder.next_part().into_bytes());
    }
    Some(other)
}

fn fuzz_structured_stream(selector: u8, data: &[u8]) {
    if data.len() < 4 {
        return;
    }
    let ur_type = match (selector >> 1) % 3 {
        0 => UrType::FrostEnvelope,
        1 => UrType::CryptoPsbt,
        _ => UrType::Psbt,
    };
    let frag_span = MAX_STRUCTURED_FRAGMENT_LEN - MIN_FRAGMENT_LEN + 1;
    let max_fragment_len = MIN_FRAGMENT_LEN + usize::from(data[0]) % frag_span;
    let len_raw = usize::from(u16::from_le_bytes([data[1], data[2]]));
    let body = &data[3..];
    let max_payload = body.len().min(MAX_STRUCTURED_PAYLOAD);
    let payload_len = (len_raw % max_payload) + 1;
    let (payload, mut ops) = body.split_at(payload_len);

    let Ok(mut encoder) = UrEncoder::new(ur_type, payload, max_fragment_len) else {
        return;
    };
    let frag_count = encoder.fragment_count();
    let max_parts = frag_count * 3;
    let part_count = next_u16(&mut ops).map_or(max_parts, |raw| (usize::from(raw) % max_parts) + 1);
    let mut stream: Vec<Vec<u8>> = (0..part_count)
        .map(|_| encoder.next_part().into_bytes())
        .collect();

    let mut_spec = if (selector >> 3) & 1 != 0 {
        match (next_u16(&mut ops), next_u16(&mut ops), next_u8(&mut ops)) {
            (Some(part_sel), Some(byte_sel), Some(new_byte)) => {
                Some((part_sel, byte_sel, new_byte))
            }
            _ => None,
        }
    } else {
        None
    };

    apply_bulk_transform(selector, frag_count, &mut stream, &mut ops);
    apply_stream_ops(&mut stream, max_parts * 2, &mut ops);
    let foreign = if (selector >> 6) & 1 != 0 {
        interleave_foreign(ur_type, payload, max_fragment_len, &mut stream, &mut ops)
    } else {
        None
    };

    if let Some((part_sel, byte_sel, new_byte)) = mut_spec {
        if !stream.is_empty() {
            let part_idx = usize::from(part_sel) % stream.len();
            let target = &mut stream[part_idx];
            if !target.is_empty() {
                let byte_idx = usize::from(byte_sel) % target.len();
                target[byte_idx] = new_byte;
            }
        }
    }

    let mut decoder = UrDecoder::new();
    for part in &stream {
        if let Ok(Received::Complete(message)) = decoder.receive(part) {
            assert_eq!(message.ur_type, ur_type);
            let is_foreign = foreign.as_deref() == Some(message.payload.as_slice());
            assert!(message.payload == payload || is_foreign);
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&mode, rest)) = data.split_first() else {
        return;
    };
    if mode & 1 == 0 {
        fuzz_raw_parts(rest);
    } else {
        fuzz_structured_stream(mode, rest);
    }
});
