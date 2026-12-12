//! This module reads DER TLV values and RFC 5280 timestamps without recursion or allocation.

#![forbid(unsafe_code)]

use crate::TlsError;

/// A peer leaf certificate may be at most 64 KiB in DER form.
pub const MAX_CERT_DER_BYTES: usize = 64 * 1024;

/// DER tag for `BOOLEAN`.
pub(crate) const TAG_BOOLEAN: u8 = 0x01;
/// DER tag for `INTEGER`.
pub(crate) const TAG_INTEGER: u8 = 0x02;
/// DER tag for `BIT STRING`.
pub(crate) const TAG_BIT_STRING: u8 = 0x03;
/// DER tag for `OCTET STRING`.
pub(crate) const TAG_OCTET_STRING: u8 = 0x04;
/// DER tag for `OBJECT IDENTIFIER`.
pub(crate) const TAG_OID: u8 = 0x06;
/// DER tag for `UTCTime`.
pub(crate) const TAG_UTC_TIME: u8 = 0x17;
/// DER tag for `GeneralizedTime`.
pub(crate) const TAG_GENERALIZED_TIME: u8 = 0x18;
/// DER tag for `SEQUENCE`.
pub(crate) const TAG_SEQUENCE: u8 = 0x30;
/// DER tag for context-specific explicit `[0]` (X.509 version).
pub(crate) const TAG_CTX_0_EXPLICIT: u8 = 0xA0;
/// DER tag for context-specific implicit `[1]` (`issuerUniqueID`).
pub(crate) const TAG_CTX_1_IMPLICIT: u8 = 0x81;
/// DER tag for context-specific implicit `[2]` (`subjectUniqueID`).
pub(crate) const TAG_CTX_2_IMPLICIT: u8 = 0x82;
/// DER tag for context-specific explicit `[3]` (`extensions`).
pub(crate) const TAG_CTX_3_EXPLICIT: u8 = 0xA3;

/// One parsed DER tag-length-value element borrowing from the certificate buffer.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Tlv<'a> {
    pub(crate) tag: u8,
    pub(crate) raw_start: usize,
    pub(crate) raw: &'a [u8],
    pub(crate) value_start: usize,
    pub(crate) value: &'a [u8],
}

/// Cursor over a DER byte slice that enforces definite shortest-form lengths.
#[derive(Debug, Clone)]
pub(crate) struct DerReader<'a> {
    bytes: &'a [u8],
    offset: usize,
    base_offset: usize,
}

impl<'a> DerReader<'a> {
    /// Creates a reader at offset zero over `bytes`.
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self::with_base(bytes, 0)
    }

    /// Creates a reader over a nested slice starting at `base_offset` inside the outer buffer.
    pub(crate) fn with_base(bytes: &'a [u8], base_offset: usize) -> Self {
        Self {
            bytes,
            offset: 0,
            base_offset,
        }
    }

    /// Reports whether every byte in this slice has been consumed.
    pub(crate) fn is_empty(&self) -> bool {
        self.offset == self.bytes.len()
    }

    /// Peeks the next tag byte without advancing the cursor.
    pub(crate) fn peek_tag(&self) -> Option<u8> {
        self.bytes.get(self.offset).copied()
    }

    /// Fails when trailing bytes remain after the expected structure.
    pub(crate) fn expect_end(&self) -> Result<(), TlsError> {
        if self.is_empty() {
            Ok(())
        } else {
            Err(TlsError::MalformedCertificate)
        }
    }

    /// Reads the next TLV and rejects indefinite, non-minimal or high-tag encodings.
    pub(crate) fn read_tlv(&mut self) -> Result<Tlv<'a>, TlsError> {
        let start = self.offset;
        let tag = *self
            .bytes
            .get(self.offset)
            .ok_or(TlsError::MalformedCertificate)?;
        if (tag & 0x1F) == 0x1F {
            return Err(TlsError::MalformedCertificate);
        }
        self.offset += 1;
        let len = self.read_length()?;
        let val_start = self.offset;
        let val_end = val_start
            .checked_add(len)
            .filter(|&end| end <= self.bytes.len())
            .ok_or(TlsError::MalformedCertificate)?;
        self.offset = val_end;
        Ok(Tlv {
            tag,
            raw_start: self.base_offset + start,
            raw: &self.bytes[start..val_end],
            value_start: self.base_offset + val_start,
            value: &self.bytes[val_start..val_end],
        })
    }

    /// Reads the next TLV and requires its tag to equal `expected`.
    pub(crate) fn expect_tag(&mut self, expected: u8) -> Result<Tlv<'a>, TlsError> {
        let tlv = self.read_tlv()?;
        if tlv.tag == expected {
            Ok(tlv)
        } else {
            Err(TlsError::MalformedCertificate)
        }
    }

    /// Reads a definite shortest-form DER length.
    fn read_length(&mut self) -> Result<usize, TlsError> {
        let first = *self
            .bytes
            .get(self.offset)
            .ok_or(TlsError::MalformedCertificate)?;
        self.offset += 1;
        if first < 0x80 {
            return Ok(usize::from(first));
        }
        if first == 0x80 || first == 0xFF {
            return Err(TlsError::MalformedCertificate);
        }
        let count = usize::from(first & 0x7F);
        if count > 4 || self.bytes.len() - self.offset < count {
            return Err(TlsError::MalformedCertificate);
        }
        let len_bytes = &self.bytes[self.offset..self.offset + count];
        if len_bytes[0] == 0 {
            return Err(TlsError::MalformedCertificate);
        }
        self.offset += count;
        let mut len = 0usize;
        for &byte in len_bytes {
            len = (len << 8) | usize::from(byte);
        }
        if len < 0x80 {
            return Err(TlsError::MalformedCertificate);
        }
        Ok(len)
    }
}

/// Parses an RFC 5280 `UTCTime` or `GeneralizedTime` on or after 1970-01-01 into Unix seconds.
pub(crate) fn parse_time(tlv: Tlv<'_>) -> Result<u64, TlsError> {
    match tlv.tag {
        TAG_UTC_TIME => parse_utc_time(tlv.value),
        TAG_GENERALIZED_TIME => parse_generalized_time(tlv.value),
        _ => Err(TlsError::MalformedCertificate),
    }
}

/// Parses `YYMMDDHHMMSSZ` per RFC 5280 section 4.1.2.5.1.
fn parse_utc_time(bytes: &[u8]) -> Result<u64, TlsError> {
    if bytes.len() != 13 || bytes[12] != b'Z' {
        return Err(TlsError::MalformedCertificate);
    }
    let yy = parse_digits(&bytes[0..2])?;
    let year = if yy >= 50 { 1900 + yy } else { 2000 + yy };
    let month = parse_digits(&bytes[2..4])?;
    let day = parse_digits(&bytes[4..6])?;
    let hour = parse_digits(&bytes[6..8])?;
    let minute = parse_digits(&bytes[8..10])?;
    let second = parse_digits(&bytes[10..12])?;
    civil_to_unix(year, month, day, hour, minute, second)
}

/// Parses `YYYYMMDDHHMMSSZ` per RFC 5280 section 4.1.2.5.2.
fn parse_generalized_time(bytes: &[u8]) -> Result<u64, TlsError> {
    if bytes.len() != 15 || bytes[14] != b'Z' {
        return Err(TlsError::MalformedCertificate);
    }
    let year = parse_digits(&bytes[0..4])?;
    let month = parse_digits(&bytes[4..6])?;
    let day = parse_digits(&bytes[6..8])?;
    let hour = parse_digits(&bytes[8..10])?;
    let minute = parse_digits(&bytes[10..12])?;
    let second = parse_digits(&bytes[12..14])?;
    civil_to_unix(year, month, day, hour, minute, second)
}

/// Parses a non-empty ASCII decimal slice into a `u32`.
fn parse_digits(slice: &[u8]) -> Result<u32, TlsError> {
    let mut value = 0u32;
    for &byte in slice {
        if !byte.is_ascii_digit() {
            return Err(TlsError::MalformedCertificate);
        }
        value = value * 10 + u32::from(byte - b'0');
    }
    Ok(value)
}

/// Validates Gregorian calendar bounds and converts UTC fields into Unix epoch seconds.
fn civil_to_unix(
    year: u32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
) -> Result<u64, TlsError> {
    if year < 1970 || !(1..=12).contains(&month) {
        return Err(TlsError::MalformedCertificate);
    }
    let max_day = days_in_month(year, month);
    if !(1..=max_day).contains(&day) || hour > 23 || minute > 59 || second > 59 {
        return Err(TlsError::MalformedCertificate);
    }
    let days = days_since_epoch(year, month, day).ok_or(TlsError::MalformedCertificate)?;
    let secs = days * 86_400 + u64::from(hour) * 3_600 + u64::from(minute) * 60 + u64::from(second);
    Ok(secs)
}

/// Returns the number of calendar days in `month` of `year`.
fn days_in_month(year: u32, month: u32) -> u32 {
    let leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    }
}

/// Converts a validated UTC date on or after 1970-01-01 into days since the Unix epoch.
fn days_since_epoch(year: u32, month: u32, day: u32) -> Option<u64> {
    let adjusted_year = i64::from(year) - i64::from(month <= 2);
    let era = adjusted_year.div_euclid(400);
    let year_of_era = (adjusted_year - era * 400) as u64;
    let month_adj = u64::from(if month > 2 { month - 3 } else { month + 9 });
    let day_of_year = (153 * month_adj + 2) / 5 + u64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era as i64 - 719_468;
    u64::try_from(days).ok()
}
