//! An encoder for requests. It writes every head in its shortest form, and each caller writes map
//! keys in canonical order, which the tests check by decoding every request under the strict rules.

const MAJOR_UNSIGNED: u8 = 0;
const MAJOR_NEGATIVE: u8 = 1;
const MAJOR_BYTES: u8 = 2;
const MAJOR_TEXT: u8 = 3;
const MAJOR_ARRAY: u8 = 4;
const MAJOR_MAP: u8 = 5;

const FALSE: u8 = 0xf4;
const TRUE: u8 = 0xf5;

/// Builds one CTAP request: the command byte, then its CBOR parameters.
///
/// A request carries only public data and ciphertext, so its buffer is an ordinary `Vec`.
#[derive(Debug)]
pub(crate) struct Encoder {
    out: Vec<u8>,
}

impl Encoder {
    /// Starts a request with its command byte.
    pub(crate) fn command(command: u8) -> Self {
        Self { out: vec![command] }
    }

    /// Starts bare CBOR with no command byte, for tests and size checks.
    #[cfg(test)]
    pub(crate) fn bare() -> Self {
        Self { out: Vec::new() }
    }

    fn head(&mut self, major: u8, value: u64) -> &mut Self {
        let major = major << 5;
        if value < 24 {
            self.out.push(major | value as u8);
        } else if let Ok(byte) = u8::try_from(value) {
            self.out.extend_from_slice(&[major | 24, byte]);
        } else if let Ok(half) = u16::try_from(value) {
            self.out.push(major | 25);
            self.out.extend_from_slice(&half.to_be_bytes());
        } else if let Ok(word) = u32::try_from(value) {
            self.out.push(major | 26);
            self.out.extend_from_slice(&word.to_be_bytes());
        } else {
            self.out.push(major | 27);
            self.out.extend_from_slice(&value.to_be_bytes());
        }
        self
    }

    pub(crate) fn uint(&mut self, value: u64) -> &mut Self {
        self.head(MAJOR_UNSIGNED, value)
    }

    pub(crate) fn int(&mut self, value: i64) -> &mut Self {
        match u64::try_from(value) {
            Ok(unsigned) => self.head(MAJOR_UNSIGNED, unsigned),
            // CBOR stores -1 - value, which equals !value in two's complement.
            Err(_) => self.head(MAJOR_NEGATIVE, !value as u64),
        }
    }

    pub(crate) fn bytes(&mut self, bytes: &[u8]) -> &mut Self {
        self.head(MAJOR_BYTES, bytes.len() as u64);
        self.out.extend_from_slice(bytes);
        self
    }

    pub(crate) fn text(&mut self, text: &str) -> &mut Self {
        self.head(MAJOR_TEXT, text.len() as u64);
        self.out.extend_from_slice(text.as_bytes());
        self
    }

    pub(crate) fn bool(&mut self, value: bool) -> &mut Self {
        self.out.push(if value { TRUE } else { FALSE });
        self
    }

    pub(crate) fn array(&mut self, len: usize) -> &mut Self {
        self.head(MAJOR_ARRAY, len as u64)
    }

    pub(crate) fn map(&mut self, len: usize) -> &mut Self {
        self.head(MAJOR_MAP, len as u64)
    }

    pub(crate) fn finish(self) -> Vec<u8> {
        self.out
    }
}
