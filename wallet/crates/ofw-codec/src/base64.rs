//! This module encodes and decodes RFC 4648 section 4 base64 with the standard alphabet and `=`
//! padding.

use std::io;

use ofw_secret::Secret;

mod decode;
pub use decode::{decode, decode_secret};

/// This is the standard alphabet. Each symbol's value is its index.
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// This fills out the last group of symbols.
const PAD: u8 = b'=';

/// This is how many bits one symbol holds.
const SYMBOL_BITS: usize = 6;

/// This keeps the lowest symbol's bits.
const SYMBOL_MASK: u32 = (1 << SYMBOL_BITS) - 1;

/// This is how many bits one byte holds.
const BYTE_BITS: usize = 8;

/// This is how many values one byte can take.
const BYTE_VALUES: usize = 1 << BYTE_BITS;

/// This is how many symbols make a group. A group holds `GROUP_BYTES` bytes.
const GROUP_SYMBOLS: usize = 4;

/// This is how many bytes one group of symbols holds.
const GROUP_BYTES: usize = 3;

/// This is the most padding a group takes. A one-byte group needs two `=` bytes.
const MAX_PADDING: usize = 2;

/// This marks a character outside the alphabet in [`VALUES`].
const NOT_A_SYMBOL: u8 = u8::MAX;

/// This gives each character's value as a symbol, or [`NOT_A_SYMBOL`].
const VALUES: [u8; BYTE_VALUES] = symbol_values();

/// `encoded_len` gives the exact base64 length in bytes for `byte_len` input bytes, or `None` when
/// the encoded length would overflow `usize`.
pub fn encoded_len(byte_len: usize) -> Option<usize> {
    byte_len.div_ceil(GROUP_BYTES).checked_mul(GROUP_SYMBOLS)
}

/// `encode` writes bytes as base64 with the standard alphabet. A last group of one or two bytes
/// gets `=` padding.
///
/// The text is a plain `String`, so `encode` must never get a secret. For secret input, use
/// [`encode_into`] with a [`Secret`] or a writer that wipes its own buffer.
///
/// # Panics
///
/// `encode` panics when the text would need more than `isize::MAX` bytes, the most a `String`
/// holds. That takes a slice of roughly three quarters of `isize::MAX` bytes.
pub fn encode(bytes: &[u8]) -> String {
    let capacity = encoded_len(bytes.len()).expect("base64 length overflows usize");
    let mut text = String::with_capacity(capacity);
    for group in bytes.chunks(GROUP_BYTES) {
        encode_group(group, |symbol| text.push(char::from(symbol)));
    }
    text
}

/// `encode_into` writes `bytes` as padded standard base64 straight into `out` without allocating
/// an intermediate string. For secret input, `out` must be a [`Secret`] or a writer that wipes
/// its own buffer.
///
/// Each group of four symbols passes through a [`Secret`]. `encode_into` wipes that buffer before
/// the next group and on every exit, including an unwinding panic. So the base64 of a secret
/// leaves no copy in a buffer of `encode_into`. No value the encoder returns holds the word built
/// from each group of three input bytes. The compiler may still keep that word in a register or a
/// stack slot, which nothing wipes. Unit tests watch the `Secret` block through `ofw-secret`'s
/// drop hook, on both a normal return and a writer failure.
///
/// # Errors
///
/// On a write failure from `out`, `encode_into` keeps only the error's kind and OS error code.
/// Rebuilding the error drops any custom payload, so the returned error holds no base64 symbols.
/// A writer must still keep written bytes out of its errors, because nothing wipes a dropped
/// error payload. A failed allocation of the four-byte [`Secret`] gives
/// [`io::ErrorKind::OutOfMemory`].
pub fn encode_into<W: io::Write + ?Sized>(bytes: &[u8], out: &mut W) -> io::Result<()> {
    let block = Secret::try_with_capacity(GROUP_SYMBOLS)
        .map_err(|_| io::Error::from(io::ErrorKind::OutOfMemory))?;
    #[cfg(not(test))]
    let mut block = block;
    #[cfg(test)]
    let mut block = Watched(block);
    for group in bytes.chunks(GROUP_BYTES) {
        block.clear();
        let mut pushed = Ok(());
        encode_group(group, |symbol| {
            pushed = pushed.and_then(|()| block.push(symbol));
        });
        pushed.map_err(io::Error::other)?;
        out.write_all(block.as_bytes()).map_err(strip_io_error)?;
    }
    Ok(())
}

/// This rebuilds an IO error from its OS error code or its kind, dropping any custom payload.
fn strip_io_error(error: io::Error) -> io::Error {
    let rebuilt = match error.raw_os_error() {
        Some(code) => io::Error::from_raw_os_error(code),
        None => io::Error::from(error.kind()),
    };
    drop(error);
    rebuilt
}

/// In unit tests, this wrapper records the block's bytes right before its `Secret` drops and
/// wipes them, on every exit path.
#[cfg(test)]
struct Watched(Secret);

#[cfg(test)]
impl std::ops::Deref for Watched {
    type Target = Secret;

    fn deref(&self) -> &Secret {
        &self.0
    }
}

#[cfg(test)]
impl std::ops::DerefMut for Watched {
    fn deref_mut(&mut self) -> &mut Secret {
        &mut self.0
    }
}

#[cfg(test)]
impl Drop for Watched {
    fn drop(&mut self) {
        ofw_secret::watch::watch(&mut self.0);
    }
}

/// This emits four base64 symbols for one group of one to three bytes, including any `=` padding.
/// Passing each symbol to a callback keeps the joined word out of the caller's return object.
#[inline]
fn encode_group(group: &[u8], mut emit: impl FnMut(u8)) {
    let symbols = (group.len() * BYTE_BITS).div_ceil(SYMBOL_BITS);
    let spare = symbols * SYMBOL_BITS - group.len() * BYTE_BITS;
    let bits = join(group.iter().copied(), BYTE_BITS) << spare;
    for index in (0..symbols).rev() {
        emit(ALPHABET[((bits >> (index * SYMBOL_BITS)) & SYMBOL_MASK) as usize]);
    }
    for _ in symbols..GROUP_SYMBOLS {
        emit(PAD);
    }
}

/// This joins values of `width` bits each into one number, first value highest. A group holds at
/// most 24 bits, so the number fits a `u32`.
fn join(values: impl Iterator<Item = u8>, width: usize) -> u32 {
    values.fold(0, |bits, value| (bits << width) | u32::from(value))
}

/// This builds [`VALUES`] from [`ALPHABET`].
const fn symbol_values() -> [u8; BYTE_VALUES] {
    let mut values = [NOT_A_SYMBOL; BYTE_VALUES];
    let mut index = 0;
    while index < ALPHABET.len() {
        values[ALPHABET[index] as usize] = index as u8;
        index += 1;
    }
    values
}

#[cfg(test)]
mod tests {
    use std::io;

    use ofw_secret::watch::{self, Wiped};
    use ofw_secret::DropSnapshot;

    use super::{encode_into, GROUP_SYMBOLS};

    /// This writer accepts a fixed number of bytes and then fails, so a test can interrupt
    /// [`encode_into`] while its block holds encoded symbols.
    struct FailingWriter {
        remaining: usize,
    }

    impl io::Write for FailingWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.remaining == 0 {
                return Err(io::Error::new(io::ErrorKind::WriteZero, "writer full"));
            }
            let take = buf.len().min(self.remaining);
            self.remaining -= take;
            Ok(take)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn assert_wiped_block(record: &[Wiped], expected_before: &[u8]) {
        assert_eq!(record.len(), 1, "one block was watched");
        assert_eq!(record[0].before(), expected_before);
        assert_eq!(
            record[0].after(),
            DropSnapshot {
                len: 0,
                bytes: vec![0; GROUP_SYMBOLS],
            }
        );
    }

    #[test]
    fn encode_into_wipes_its_block_on_drop() {
        watch::take();
        let mut out = Vec::new();
        encode_into(b"open sesame", &mut out).expect("encoding succeeds");
        assert_eq!(out, b"b3BlbiBzZXNhbWU=");
        assert_wiped_block(&watch::take(), b"bWU=");
    }

    #[test]
    fn encode_into_wipes_its_block_when_the_writer_fails() {
        const BYTES_BEFORE_FAIL: usize = 2;
        watch::take();
        let mut out = FailingWriter {
            remaining: BYTES_BEFORE_FAIL,
        };
        let err = encode_into(b"open sesame", &mut out).expect_err("writer fails partway");
        assert_eq!(err.kind(), io::ErrorKind::WriteZero);
        assert_wiped_block(&watch::take(), b"b3Bl");
    }
}
