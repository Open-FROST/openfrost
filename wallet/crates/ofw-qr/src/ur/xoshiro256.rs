//! Xoshiro256** PRNG seeded deterministically from SHA-256 of public part metadata.
//!
//! This generator is part of the BCR-2024-001 wire format and draws no OS randomness.

use sha2::{Digest, Sha256};

/// Scale factor matching `((double)UINT64_MAX) + 1` in bc-ur (exact 2^64 in IEEE-754 f64).
const U64_MAX_PLUS_ONE: f64 = (u64::MAX as f64) + 1.0;

/// Deterministic Xoshiro256** state used to pick fountain degrees and fragment sets.
pub(super) struct Xoshiro256 {
    s: [u64; 4],
}

impl Xoshiro256 {
    /// Seeds the generator from the SHA-256 digest of `bytes` as four big-endian `u64` words.
    pub(super) fn from_seed(bytes: &[u8]) -> Self {
        let digest = Sha256::digest(bytes);
        let mut s = [0u64; 4];
        for (slot, chunk) in s.iter_mut().zip(digest.chunks_exact(8)) {
            *slot = u64::from_be_bytes([
                chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
            ]);
        }
        Self { s }
    }

    /// Seeds the generator from `seq_num || checksum` in big-endian byte order (BCR-2024-001).
    pub(super) fn from_seq_and_checksum(seq_num: u32, checksum: u32) -> Self {
        let seq = seq_num.to_be_bytes();
        let crc = checksum.to_be_bytes();
        let seed = [
            seq[0], seq[1], seq[2], seq[3], crc[0], crc[1], crc[2], crc[3],
        ];
        Self::from_seed(&seed)
    }

    #[cfg(test)]
    pub(super) fn from_str(text: &str) -> Self {
        Self::from_seed(text.as_bytes())
    }

    #[cfg(test)]
    pub(super) fn from_crc32(checksum: u32) -> Self {
        Self::from_seed(&checksum.to_be_bytes())
    }

    #[cfg(test)]
    pub(super) fn from_state(s: [u64; 4]) -> Self {
        Self { s }
    }

    /// Advances the state and returns the next 64-bit output.
    pub(super) fn next(&mut self) -> u64 {
        let result = self.s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;

        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];

        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);

        result
    }

    /// Draws an IEEE-754 `f64` matching bc-ur's `next() / (((double)UINT64_MAX) + 1)`.
    pub(super) fn next_double(&mut self) -> f64 {
        (self.next() as f64) / U64_MAX_PLUS_ONE
    }

    /// Draws an integer in `low..=high`, clamping if `next_double` rounds up to `1.0`.
    pub(super) fn next_int(&mut self, low: u64, high: u64) -> u64 {
        let span = high.saturating_sub(low).saturating_add(1);
        let offset = (self.next_double() * (span as f64)) as u64;
        // `next_double` can round up to 1.0 about once in 2^54 draws, which would push
        // `low + offset` to `high + 1`. Clamp to the last index.
        low.saturating_add(offset).min(high)
    }

    #[cfg(test)]
    pub(super) fn next_byte(&mut self) -> u8 {
        self.next_int(0, 255) as u8
    }

    #[cfg(test)]
    pub(super) fn next_data(&mut self, count: usize) -> Vec<u8> {
        (0..count).map(|_| self.next_byte()).collect()
    }
}
