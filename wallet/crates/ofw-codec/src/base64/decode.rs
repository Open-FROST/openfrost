use super::{
    BYTE_BITS, GROUP_BYTES, GROUP_SYMBOLS, MAX_PADDING, NOT_A_SYMBOL, PAD, SYMBOL_BITS, VALUES,
};
use crate::CodecError;
use ofw_secret::Secret;

const SHIFT: usize = BYTE_BITS - SYMBOL_BITS;

/// `decode` reads base64 with the standard alphabet and `=` padding, and refuses any other form.
///
/// It checks the text in three steps, and the first step that fails gives the error.
///
/// 1. Every character must be a symbol or `=`. Whitespace, the URL-safe `-` and `_`, and any
///    other character give [`CodecError::InvalidChar`] at the first such character.
/// 2. The text's length must be a multiple of four, with at most two `=` and only at its end.
///    Otherwise the error is [`CodecError::BadPadding`].
/// 3. The bits the last symbol holds after the last whole byte must be zero. Otherwise the error
///    is [`CodecError::NonZeroTrailingBits`].
pub fn decode(text: &str) -> Result<Vec<u8>, CodecError> {
    let (body, len) = checked_body(text)?;
    let mut bytes = vec![0; len];
    fill(body, &mut bytes);
    Ok(bytes)
}

/// Decode the same canonical text as [`decode`] into fixed wiping storage.
/// The caller owns the input and drops the returned [`Secret`] after use.
pub fn decode_secret(text: &str) -> Result<Secret, CodecError> {
    let (body, len) = checked_body(text)?;
    let mut bytes = Secret::zeroed(len);
    fill(body, bytes.as_mut_bytes());
    Ok(bytes)
}

fn checked_body(text: &str) -> Result<(&[u8], usize), CodecError> {
    let symbols = text.as_bytes();
    if let Some(at) = symbols
        .iter()
        .position(|&symbol| symbol != PAD && VALUES[usize::from(symbol)] == NOT_A_SYMBOL)
    {
        return Err(CodecError::InvalidChar { at });
    }
    let body = unpadded(symbols)?;
    let padding = symbols.len() - body.len();
    let spare = padding * SHIFT;
    if let Some(&last) = body.last() {
        if VALUES[usize::from(last)] & ((1 << spare) - 1) != 0 {
            return Err(CodecError::NonZeroTrailingBits);
        }
    }
    Ok((body, symbols.len() / GROUP_SYMBOLS * GROUP_BYTES - padding))
}

/// This splits the padding off, and checks that the padding fills out the last group and nothing
/// else. The symbols before the padding hold no `=`.
fn unpadded(symbols: &[u8]) -> Result<&[u8], CodecError> {
    let end = symbols
        .iter()
        .position(|&symbol| symbol == PAD)
        .unwrap_or(symbols.len());
    let (body, padding) = symbols.split_at(end);
    let padded = padding.len() <= MAX_PADDING && padding.iter().all(|&symbol| symbol == PAD);
    if padded && symbols.len().is_multiple_of(GROUP_SYMBOLS) {
        Ok(body)
    } else {
        Err(CodecError::BadPadding)
    }
}

// Each output byte spans two adjacent symbols. Write it directly to its
// destination so even the last padded group needs no temporary array.
fn fill(body: &[u8], bytes: &mut [u8]) {
    let groups = body
        .chunks(GROUP_SYMBOLS)
        .zip(bytes.chunks_mut(GROUP_BYTES));
    for (symbols, out) in groups {
        for (i, byte) in out.iter_mut().enumerate() {
            let shift = (i + 1) * SHIFT;
            *byte = (VALUES[usize::from(symbols[i])] << shift)
                | (VALUES[usize::from(symbols[i + 1])] >> (SYMBOL_BITS - shift));
        }
    }
}
