//! Bound OS strings before building a path or copying a descriptor.

#[cfg(any(target_os = "macos", test, feature = "fuzzing"))]
/// Accept a single macOS callout component under `/dev`.
pub fn callout(value: &str) -> Option<&str> {
    let suffix = crate::text(value)?.strip_prefix("/dev/cu.")?;
    if suffix.is_empty() || suffix.contains('/') {
        return None;
    }
    Some(value)
}

#[cfg(any(target_os = "linux", test, feature = "fuzzing"))]
pub(crate) mod sysfs {
    pub(crate) const HEX_DIGITS: usize = 4;
    const MAX_INDEX_DIGITS: usize = 10;

    /// Accept a numbered Linux USB serial tty name.
    pub fn tty_name(name: &str) -> Option<&str> {
        let index = name
            .strip_prefix("ttyACM")
            .or_else(|| name.strip_prefix("ttyUSB"))?;
        if !(1..=MAX_INDEX_DIGITS).contains(&index.len())
            || !index.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        Some(name)
    }

    /// Remove at most one final line feed and check the text and byte bound.
    pub fn attribute(bytes: &[u8], limit: usize) -> Option<&str> {
        let raw = bytes.strip_suffix(b"\n").unwrap_or(bytes);
        if raw.len() > limit {
            return None;
        }
        crate::text(std::str::from_utf8(raw).ok()?)
    }

    /// Parse four hexadecimal digits without prefixes or signs.
    pub fn usb_id(value: &str) -> Option<u16> {
        if value.len() != HEX_DIGITS || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u16::from_str_radix(value, 16).ok()
    }
}
