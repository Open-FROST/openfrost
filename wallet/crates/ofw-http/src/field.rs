//! This module holds the byte classes of RFC 9110's field grammar, which the request and the
//! response both use.

/// These are the characters a token may hold besides letters and digits (RFC 9110 section 5.6.2).
const TOKEN_MARKS: &[u8] = b"!#$%&'*+-.^_`|~";

/// This says whether `text` is a token, such as a method or a header's name.
pub(crate) fn is_token(text: &[u8]) -> bool {
    !text.is_empty()
        && text
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || TOKEN_MARKS.contains(byte))
}

/// This says whether `text` may stand as a header's value. Spaces, tabs, visible ASCII and bytes
/// above ASCII are allowed. Every other control byte is refused, including CR and LF, which would
/// end the line.
pub(crate) fn is_field_value(text: &[u8]) -> bool {
    text.iter()
        .all(|&byte| byte == b' ' || byte == b'\t' || byte.is_ascii_graphic() || byte >= 0x80)
}

/// This says whether `text` is one or more visible ASCII characters, with no space or control
/// byte. A request's path and host must pass.
pub(crate) fn is_visible_ascii(text: &[u8]) -> bool {
    !text.is_empty() && text.iter().all(u8::is_ascii_graphic)
}
