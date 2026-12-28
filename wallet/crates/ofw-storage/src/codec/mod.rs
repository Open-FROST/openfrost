//! Deterministic `OFWL` v1 binary log measurer, in-place [`Secret`] encoder and hostile parser.

#![forbid(unsafe_code)]

mod decode;

pub(crate) use decode::decode_plaintext;

use ofw_keyslot::RekeyClock;
use ofw_secret::Secret;
use ofw_tls::{CertPin, PinKind, PinTarget};

use crate::record::{
    AppendedEvent, RecordKey, WalletData, MAX_CONFIGS, MAX_CONFIGS_SECTION_BYTES,
    MAX_CONFIG_VALUE_BYTES, MAX_EVENTS, MAX_EVENTS_SECTION_BYTES, MAX_EVENT_PAYLOAD_BYTES,
    MAX_PLAINTEXT_BYTES, MAX_RECORDS, MAX_SECRETS, MAX_SECRET_VALUE_BYTES, MAX_SNAPSHOT_BYTES,
    MAX_TLS_PINS,
};
use crate::FormatError;

pub(super) const OFWL_MAGIC: &[u8; 4] = b"OFWL";
pub(super) const OFWL_VERSION: u8 = 1;
pub(super) const HEADER_LEN: usize = 38;
pub(super) const RECORD_HEADER_LEN: usize = 13;
pub(super) const KIND_SNAPSHOT: u8 = 0x01;
pub(super) const KIND_TLS_PIN: u8 = 0x02;
pub(super) const KIND_SCOPED_SECRET: u8 = 0x04;
pub(super) const KIND_CONFIG_BLOB: u8 = 0x05;
pub(super) const KIND_APPENDED_EVENT: u8 = 0x06;
pub(super) const PIN_KIND_LEAF: u8 = 1;
pub(super) const PIN_KIND_SPKI: u8 = 2;

enum RecordRef<'a> {
    Snapshot(&'a [u8]),
    TlsPin(&'a PinTarget, CertPin),
    Secret(&'a RecordKey, &'a Secret),
    Config(&'a RecordKey, &'a [u8]),
    Event(&'a AppendedEvent),
}

impl RecordRef<'_> {
    fn kind(&self) -> u8 {
        match self {
            Self::Snapshot(_) => KIND_SNAPSHOT,
            Self::TlsPin(_, _) => KIND_TLS_PIN,
            Self::Secret(_, _) => KIND_SCOPED_SECRET,
            Self::Config(_, _) => KIND_CONFIG_BLOB,
            Self::Event(_) => KIND_APPENDED_EVENT,
        }
    }

    fn payload_len(&self) -> usize {
        match self {
            Self::Snapshot(bytes) => bytes.len(),
            Self::TlsPin(target, _) => 2 + 2 + target.server.verify_name().len() + 1 + 32,
            Self::Secret(k, s) => 1 + k.as_str().len() + s.len(),
            Self::Config(k, v) => 1 + k.as_str().len() + v.len(),
            Self::Event(ev) => 1 + ev.topic.as_str().len() + ev.payload.len(),
        }
    }

    fn encode_payload(&self, out: &mut Secret) -> Result<(), FormatError> {
        let cap = |_| FormatError::Capacity;
        match self {
            Self::Snapshot(bytes) => out.push_bytes(bytes).map_err(cap),
            Self::TlsPin(target, pin) => encode_pin_payload(target, *pin, out),
            Self::Secret(k, s) => encode_keyed_payload(k, s.as_bytes(), out),
            Self::Config(k, v) => encode_keyed_payload(k, v, out),
            Self::Event(ev) => encode_keyed_payload(&ev.topic, &ev.payload, out),
        }
    }
}

fn encode_pin_payload(
    target: &PinTarget,
    pin: CertPin,
    out: &mut Secret,
) -> Result<(), FormatError> {
    let host = target.server.verify_name();
    let host_len = u16::try_from(host.len()).map_err(|_| FormatError::InvalidPin)?;
    let kind_byte = match pin.kind() {
        PinKind::LeafSha256 => PIN_KIND_LEAF,
        PinKind::SpkiSha256 => PIN_KIND_SPKI,
    };
    let cap = |_| FormatError::Capacity;
    out.push_bytes(&target.port.to_le_bytes()).map_err(cap)?;
    out.push_bytes(&host_len.to_le_bytes()).map_err(cap)?;
    out.push_bytes(host.as_bytes()).map_err(cap)?;
    out.push(kind_byte).map_err(cap)?;
    out.push_bytes(pin.digest()).map_err(cap)
}

fn encode_keyed_payload(
    key: &RecordKey,
    value: &[u8],
    out: &mut Secret,
) -> Result<(), FormatError> {
    let key_len = u8::try_from(key.as_str().len()).map_err(|_| FormatError::InvalidKey)?;
    let cap = |_| FormatError::Capacity;
    out.push(key_len).map_err(cap)?;
    out.push_bytes(key.as_str().as_bytes()).map_err(cap)?;
    out.push_bytes(value).map_err(cap)
}

fn collect_ordered_records(data: &WalletData) -> Result<Vec<(u64, RecordRef<'_>)>, FormatError> {
    let mut items = Vec::new();
    if let Some((seq, bytes)) = &data.snapshot {
        items.push((*seq, RecordRef::Snapshot(bytes.as_bytes())));
    }
    for (target, pin) in &data.pins {
        let seq = *data.pin_seqs.get(target).ok_or(FormatError::BadSequence)?;
        items.push((seq, RecordRef::TlsPin(target, *pin)));
    }
    for (key, (seq, secret)) in &data.secrets {
        items.push((*seq, RecordRef::Secret(key, secret)));
    }
    for (key, (seq, val)) in &data.configs {
        items.push((*seq, RecordRef::Config(key, val)));
    }
    for ev in &data.events {
        items.push((ev.seq, RecordRef::Event(ev)));
    }
    items.sort_by_key(|(seq, _)| *seq);
    Ok(items)
}

pub(super) fn validate_clock(clock: RekeyClock) -> Result<(), FormatError> {
    if clock.rekey_clock < 0 || clock.latest_clock < 0 || clock.latest_clock < clock.rekey_clock {
        return Err(FormatError::BadClock);
    }
    Ok(())
}

fn validate_data_caps(data: &WalletData) -> Result<(), FormatError> {
    let snap_ok = data
        .snapshot
        .as_ref()
        .is_none_or(|(_, b)| b.len() <= MAX_SNAPSHOT_BYTES);
    let sec_ok = data.secrets.len() <= MAX_SECRETS
        && data
            .secrets
            .values()
            .all(|(_, s)| s.len() <= MAX_SECRET_VALUE_BYTES);
    let cfg_ok = data.configs.len() <= MAX_CONFIGS
        && data
            .configs
            .values()
            .all(|(_, v)| v.len() <= MAX_CONFIG_VALUE_BYTES)
        && data.configs_encoded_bytes() <= MAX_CONFIGS_SECTION_BYTES;
    let ev_ok = data.events.len() <= MAX_EVENTS
        && data
            .events
            .iter()
            .all(|ev| ev.payload.len() <= MAX_EVENT_PAYLOAD_BYTES)
        && data.events_encoded_bytes() <= MAX_EVENTS_SECTION_BYTES;
    if !snap_ok || data.pins.len() > MAX_TLS_PINS || !sec_ok || !cfg_ok || !ev_ok {
        return Err(FormatError::LimitExceeded);
    }
    Ok(())
}

/// Computes the exact `OFWL` v1 encoded length of `data`, failing if any cap is exceeded.
pub(crate) fn measure_plaintext(
    data: &WalletData,
    clock_override: Option<RekeyClock>,
) -> Result<usize, FormatError> {
    validate_clock(clock_override.unwrap_or(data.rekey_clock))?;
    validate_data_caps(data)?;
    if data.next_seq == 0 {
        return Err(FormatError::BadSequence);
    }
    let items = collect_ordered_records(data)?;
    if items.len() > MAX_RECORDS {
        return Err(FormatError::LimitExceeded);
    }
    let mut total = HEADER_LEN;
    let mut prev_seq = 0u64;
    for (seq, rec) in &items {
        if *seq == 0 || *seq <= prev_seq || *seq >= data.next_seq {
            return Err(FormatError::BadSequence);
        }
        prev_seq = *seq;
        let rec_len = RECORD_HEADER_LEN
            .checked_add(rec.payload_len())
            .ok_or(FormatError::TooLarge)?;
        total = total.checked_add(rec_len).ok_or(FormatError::TooLarge)?;
        if total > MAX_PLAINTEXT_BYTES {
            return Err(FormatError::TooLarge);
        }
    }
    Ok(total)
}

/// Encodes `data` into preallocated `out` (`Secret`), writing zero plaintext to plain heap buffers.
pub(crate) fn encode_plaintext_into(
    data: &WalletData,
    clock_override: Option<RekeyClock>,
    out: &mut Secret,
) -> Result<(), FormatError> {
    let clock = clock_override.unwrap_or(data.rekey_clock);
    validate_clock(clock)?;
    let items = collect_ordered_records(data)?;
    let count = u32::try_from(items.len()).map_err(|_| FormatError::LimitExceeded)?;
    write_header(clock, data.next_seq, count, out)?;
    let cap = |_| FormatError::Capacity;
    for (seq, rec) in &items {
        let len = u32::try_from(rec.payload_len()).map_err(|_| FormatError::TooLarge)?;
        out.push_bytes(&seq.to_le_bytes()).map_err(cap)?;
        out.push(rec.kind()).map_err(cap)?;
        out.push_bytes(&len.to_le_bytes()).map_err(cap)?;
        rec.encode_payload(out)?;
    }
    Ok(())
}

fn write_header(
    clock: RekeyClock,
    next_seq: u64,
    count: u32,
    out: &mut Secret,
) -> Result<(), FormatError> {
    let cap = |_| FormatError::Capacity;
    out.push_bytes(OFWL_MAGIC).map_err(cap)?;
    out.push(OFWL_VERSION).map_err(cap)?;
    out.push_bytes(&clock.rekey_clock.to_le_bytes())
        .map_err(cap)?;
    out.push_bytes(&clock.latest_clock.to_le_bytes())
        .map_err(cap)?;
    let (has_day, day) = clock.confirmed_day.map_or((0u8, 0u32), |d| (1u8, d));
    out.push(has_day).map_err(cap)?;
    out.push_bytes(&day.to_le_bytes()).map_err(cap)?;
    out.push_bytes(&next_seq.to_le_bytes()).map_err(cap)?;
    out.push_bytes(&count.to_le_bytes()).map_err(cap)
}

/// Fuzz entry point checking hostile `OFWL` v1 parsing and deterministic re-encoding round-trips.
#[cfg(any(test, feature = "fuzzing"))]
pub fn fuzz_decode_plaintext(input: &[u8]) -> Result<(), FormatError> {
    let data = decode_plaintext(input)?;
    let expected_len = measure_plaintext(&data, None).expect("decoded state must measure");
    assert_eq!(expected_len, input.len());
    let mut reencoded =
        Secret::try_with_capacity(expected_len).expect("bounded secret capacity allocation");
    encode_plaintext_into(&data, None, &mut reencoded).expect("decoded state must re-encode");
    assert_eq!(reencoded.as_bytes(), input);
    Ok(())
}
