//! Bounds-checked slice reader for hostile keyring bytes.

use super::FormatError;

/// Bounds-checked slice reader that never panics on hostile input.
pub(super) struct Cursor<'a> {
    rest: &'a [u8],
}

impl<'a> Cursor<'a> {
    pub(super) fn new(rest: &'a [u8]) -> Self {
        Self { rest }
    }

    pub(super) fn remaining(&self) -> usize {
        self.rest.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }

    pub(super) fn take_slice(
        &mut self,
        len: usize,
        err: FormatError,
    ) -> Result<&'a [u8], FormatError> {
        let (head, tail) = self.rest.split_at_checked(len).ok_or(err)?;
        self.rest = tail;
        Ok(head)
    }

    pub(super) fn take_array<const N: usize>(
        &mut self,
        err: FormatError,
    ) -> Result<[u8; N], FormatError> {
        let slice = self.take_slice(N, err)?;
        slice.try_into().map_err(|_| err)
    }

    pub(super) fn take_u8(&mut self, err: FormatError) -> Result<u8, FormatError> {
        Ok(self.take_array::<1>(err)?[0])
    }

    pub(super) fn take_u16_le(&mut self, err: FormatError) -> Result<u16, FormatError> {
        Ok(u16::from_le_bytes(self.take_array::<2>(err)?))
    }

    pub(super) fn take_u32_le(&mut self, err: FormatError) -> Result<u32, FormatError> {
        Ok(u32::from_le_bytes(self.take_array::<4>(err)?))
    }

    pub(super) fn take_u64_le(&mut self, err: FormatError) -> Result<u64, FormatError> {
        Ok(u64::from_le_bytes(self.take_array::<8>(err)?))
    }
}

/// Sequential writer over a fixed byte array that checks the buffer is filled on finish.
pub(crate) struct ArrayWriter<const N: usize> {
    buf: [u8; N],
    pos: usize,
}

impl<const N: usize> ArrayWriter<N> {
    pub(crate) const fn new() -> Self {
        Self {
            buf: [0u8; N],
            pos: 0,
        }
    }

    pub(crate) fn put(&mut self, bytes: &[u8]) {
        let end = self.pos + bytes.len();
        self.buf[self.pos..end].copy_from_slice(bytes);
        self.pos = end;
    }

    pub(crate) fn put_byte(&mut self, byte: u8) {
        self.buf[self.pos] = byte;
        self.pos += 1;
    }

    pub(crate) fn finish(self) -> [u8; N] {
        assert_eq!(self.pos, N, "fixed array writer did not fill the buffer");
        self.buf
    }
}
