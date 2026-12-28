//! Hostile-input parser for `OFWL` v1 binary logs with pre-allocation bounds checking.

#![forbid(unsafe_code)]

use ofw_keyslot::RekeyClock;
use ofw_secret::Secret;
use ofw_tls::{CertPin, PinTarget, ServerName};

use super::{
    validate_clock, HEADER_LEN, KIND_APPENDED_EVENT, KIND_CONFIG_BLOB, KIND_SCOPED_SECRET,
    KIND_SNAPSHOT, KIND_TLS_PIN, OFWL_MAGIC, OFWL_VERSION, PIN_KIND_LEAF, PIN_KIND_SPKI,
    RECORD_HEADER_LEN,
};
use crate::record::{
    AppendedEvent, RecordKey, WalletData, MAX_CONFIGS, MAX_CONFIGS_SECTION_BYTES,
    MAX_CONFIG_VALUE_BYTES, MAX_EVENTS, MAX_EVENTS_SECTION_BYTES, MAX_EVENT_PAYLOAD_BYTES,
    MAX_PLAINTEXT_BYTES, MAX_RECORDS, MAX_SECRETS, MAX_SECRET_VALUE_BYTES, MAX_SNAPSHOT_BYTES,
    MAX_TLS_PINS,
};
use crate::FormatError;

#[derive(Default)]
struct SectionBudgets {
    configs: usize,
    events: usize,
}

struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], FormatError> {
        if self.0.len() < len {
            return Err(FormatError::Truncated);
        }
        let (head, tail) = self.0.split_at(len);
        self.0 = tail;
        Ok(head)
    }

    fn read_u8(&mut self) -> Result<u8, FormatError> {
        Ok(self.take(1)?[0])
    }

    fn read_u16(&mut self) -> Result<u16, FormatError> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    fn read_u32(&mut self) -> Result<u32, FormatError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn read_u64(&mut self) -> Result<u64, FormatError> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn read_i64(&mut self) -> Result<i64, FormatError> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
}

fn decode_header(cur: &mut Cursor<'_>) -> Result<(RekeyClock, u64, usize), FormatError> {
    if cur.0.len() < HEADER_LEN {
        return Err(FormatError::TooShort);
    }
    if cur.take(4)? != OFWL_MAGIC {
        return Err(FormatError::BadMagic);
    }
    if cur.read_u8()? != OFWL_VERSION {
        return Err(FormatError::UnsupportedVersion);
    }
    let clock = decode_clock(cur)?;
    let next_seq = cur.read_u64()?;
    let count = cur.read_u32()? as usize;
    if next_seq == 0 {
        return Err(FormatError::BadSequence);
    }
    if count > MAX_RECORDS {
        return Err(FormatError::LimitExceeded);
    }
    if count > cur.0.len() / RECORD_HEADER_LEN {
        return Err(FormatError::Truncated);
    }
    Ok((clock, next_seq, count))
}

fn decode_clock(cur: &mut Cursor<'_>) -> Result<RekeyClock, FormatError> {
    let rekey_clock = cur.read_i64()?;
    let latest_clock = cur.read_i64()?;
    let has_day = cur.read_u8()?;
    let day = cur.read_u32()?;
    let confirmed_day = match (has_day, day) {
        (0, 0) => None,
        (1, d) => Some(d),
        _ => return Err(FormatError::BadClock),
    };
    let clock = RekeyClock {
        rekey_clock,
        latest_clock,
        confirmed_day,
    };
    validate_clock(clock)?;
    Ok(clock)
}

fn decode_pin_record(seq: u64, payload: &[u8], data: &mut WalletData) -> Result<(), FormatError> {
    if data.pins.len() >= MAX_TLS_PINS {
        return Err(FormatError::LimitExceeded);
    }
    let mut cur = Cursor(payload);
    let port = cur.read_u16()?;
    let host_len = cur.read_u16()? as usize;
    let host_bytes = cur.take(host_len)?;
    let kind = cur.read_u8()?;
    let digest: [u8; 32] = cur.take(32)?.try_into().unwrap();
    if !cur.0.is_empty() {
        return Err(FormatError::InvalidPin);
    }
    let target = PinTarget::new(parse_canonical_host(host_bytes)?, port);
    let pin = match kind {
        PIN_KIND_LEAF => CertPin::LeafSha256(digest),
        PIN_KIND_SPKI => CertPin::SpkiSha256(digest),
        _ => return Err(FormatError::InvalidPin),
    };
    if data.pins.contains_key(&target) {
        return Err(FormatError::DuplicateRecord);
    }
    data.pins.insert(target.clone(), pin);
    data.pin_seqs.insert(target, seq);
    Ok(())
}

fn parse_canonical_host(raw: &[u8]) -> Result<ServerName, FormatError> {
    let host_str = std::str::from_utf8(raw).map_err(|_| FormatError::InvalidPin)?;
    let server = ServerName::parse(host_str).map_err(|_| FormatError::InvalidPin)?;
    if server.verify_name() != host_str {
        return Err(FormatError::InvalidPin);
    }
    Ok(server)
}

fn decode_keyed_slice(payload: &[u8]) -> Result<(RecordKey, &[u8]), FormatError> {
    let mut cur = Cursor(payload);
    let key_len = cur.read_u8()? as usize;
    let key_bytes = cur.take(key_len)?;
    let key_str = std::str::from_utf8(key_bytes).map_err(|_| FormatError::InvalidKey)?;
    Ok((RecordKey::parse(key_str)?, cur.0))
}

fn decode_record(
    seq: u64,
    kind: u8,
    payload: &[u8],
    data: &mut WalletData,
    budgets: &mut SectionBudgets,
) -> Result<(), FormatError> {
    match kind {
        KIND_SNAPSHOT => {
            if data.snapshot.is_some() {
                return Err(FormatError::DuplicateRecord);
            }
            if payload.len() > MAX_SNAPSHOT_BYTES {
                return Err(FormatError::LimitExceeded);
            }
            let mut secret =
                Secret::try_with_capacity(payload.len()).map_err(|_| FormatError::Capacity)?;
            secret
                .push_bytes(payload)
                .map_err(|_| FormatError::Capacity)?;
            data.snapshot = Some((seq, secret));
            Ok(())
        }
        KIND_TLS_PIN => decode_pin_record(seq, payload, data),
        KIND_SCOPED_SECRET => decode_secret_record(seq, payload, data),
        KIND_CONFIG_BLOB => decode_config_record(seq, payload, data, &mut budgets.configs),
        KIND_APPENDED_EVENT => decode_event_record(seq, payload, data, &mut budgets.events),
        _ => Err(FormatError::UnknownRecordKind),
    }
}

fn decode_secret_record(
    seq: u64,
    payload: &[u8],
    data: &mut WalletData,
) -> Result<(), FormatError> {
    if data.secrets.len() >= MAX_SECRETS {
        return Err(FormatError::LimitExceeded);
    }
    let (key, val) = decode_keyed_slice(payload)?;
    if val.len() > MAX_SECRET_VALUE_BYTES {
        return Err(FormatError::LimitExceeded);
    }
    if data.secrets.contains_key(&key) {
        return Err(FormatError::DuplicateRecord);
    }
    let mut secret = Secret::try_with_capacity(val.len()).map_err(|_| FormatError::Capacity)?;
    secret.push_bytes(val).map_err(|_| FormatError::Capacity)?;
    data.secrets.insert(key, (seq, secret));
    Ok(())
}

fn decode_config_record(
    seq: u64,
    payload: &[u8],
    data: &mut WalletData,
    used_bytes: &mut usize,
) -> Result<(), FormatError> {
    if data.configs.len() >= MAX_CONFIGS {
        return Err(FormatError::LimitExceeded);
    }
    let next_used = used_bytes
        .checked_add(RECORD_HEADER_LEN + payload.len())
        .filter(|&n| n <= MAX_CONFIGS_SECTION_BYTES)
        .ok_or(FormatError::LimitExceeded)?;
    let (key, val) = decode_keyed_slice(payload)?;
    if val.len() > MAX_CONFIG_VALUE_BYTES {
        return Err(FormatError::LimitExceeded);
    }
    if data.configs.contains_key(&key) {
        return Err(FormatError::DuplicateRecord);
    }
    *used_bytes = next_used;
    data.configs.insert(key, (seq, val.to_vec()));
    Ok(())
}

fn decode_event_record(
    seq: u64,
    payload: &[u8],
    data: &mut WalletData,
    used_bytes: &mut usize,
) -> Result<(), FormatError> {
    if data.events.len() >= MAX_EVENTS {
        return Err(FormatError::LimitExceeded);
    }
    let next_used = used_bytes
        .checked_add(RECORD_HEADER_LEN + payload.len())
        .filter(|&n| n <= MAX_EVENTS_SECTION_BYTES)
        .ok_or(FormatError::LimitExceeded)?;
    let (topic, val) = decode_keyed_slice(payload)?;
    if val.len() > MAX_EVENT_PAYLOAD_BYTES {
        return Err(FormatError::LimitExceeded);
    }
    *used_bytes = next_used;
    data.events.push(AppendedEvent {
        seq,
        topic,
        payload: val.to_vec(),
    });
    Ok(())
}

/// Parses an `OFWL` v1 plaintext byte slice with pre-allocation bounds and canonical checks.
pub(crate) fn decode_plaintext(input: &[u8]) -> Result<WalletData, FormatError> {
    if input.len() > MAX_PLAINTEXT_BYTES {
        return Err(FormatError::TooLarge);
    }
    let mut cur = Cursor(input);
    let (clock, next_seq, count) = decode_header(&mut cur)?;
    let mut data = WalletData::new(clock);
    data.next_seq = next_seq;
    let mut budgets = SectionBudgets::default();
    let mut prev_seq = 0u64;
    for _ in 0..count {
        let seq = cur.read_u64()?;
        if seq == 0 || seq <= prev_seq || seq >= next_seq {
            return Err(FormatError::BadSequence);
        }
        prev_seq = seq;
        let kind = cur.read_u8()?;
        let len = cur.read_u32()? as usize;
        let payload = cur.take(len)?;
        decode_record(seq, kind, payload, &mut data, &mut budgets)?;
    }
    if !cur.0.is_empty() {
        return Err(FormatError::TrailingBytes);
    }
    Ok(data)
}
