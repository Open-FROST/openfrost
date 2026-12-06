//! Fixed 1024-bit fragment index set for fountain coding.

use super::MAX_FRAGMENTS;

const BITS_PER_WORD: usize = 64;
const WORD_COUNT: usize = MAX_FRAGMENTS / BITS_PER_WORD;

const _: () = assert!(WORD_COUNT * BITS_PER_WORD == MAX_FRAGMENTS);

/// A fixed-size bitset holding fragment indexes in `0..MAX_FRAGMENTS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub(super) struct FragmentSet([u64; WORD_COUNT]);

impl FragmentSet {
    pub(super) const fn empty() -> Self {
        Self([0; WORD_COUNT])
    }

    pub(super) fn single(index: usize) -> Self {
        let mut set = Self::empty();
        set.insert(index);
        set
    }

    pub(super) fn insert(&mut self, index: usize) {
        if let Some(word) = self.0.get_mut(index / BITS_PER_WORD) {
            *word |= 1u64 << (index % BITS_PER_WORD);
        }
    }

    pub(super) fn contains(&self, index: usize) -> bool {
        self.0
            .get(index / BITS_PER_WORD)
            .is_some_and(|&word| (word & (1u64 << (index % BITS_PER_WORD))) != 0)
    }

    pub(super) fn len(&self) -> usize {
        self.0.iter().map(|word| word.count_ones() as usize).sum()
    }

    pub(super) fn is_simple(&self) -> bool {
        self.len() == 1
    }

    pub(super) fn single_index(&self) -> Option<usize> {
        let mut found = None;
        for (word_idx, &word) in self.0.iter().enumerate() {
            if word == 0 {
                continue;
            }
            if word.count_ones() != 1 || found.is_some() {
                return None;
            }
            found = Some(word_idx * BITS_PER_WORD + word.trailing_zeros() as usize);
        }
        found
    }

    /// Returns `true` when every index in `self` is in `other` and the sets differ.
    pub(super) fn is_strict_subset(&self, other: &Self) -> bool {
        self != other
            && self
                .0
                .iter()
                .zip(other.0.iter())
                .all(|(&a, &b)| (a & !b) == 0)
    }

    /// Returns the indexes present in `self` and absent from `other`.
    pub(super) fn difference(&self, other: &Self) -> Self {
        Self(std::array::from_fn(|i| self.0[i] & !other.0[i]))
    }

    /// Returns the indexes present in both `self` and `other`.
    pub(super) fn intersection(&self, other: &Self) -> Self {
        Self(std::array::from_fn(|i| self.0[i] & other.0[i]))
    }

    pub(super) fn iter(&self) -> FragmentSetIter {
        FragmentSetIter {
            words: self.0,
            word_idx: 0,
        }
    }

    #[cfg(test)]
    pub(super) fn to_vec(self) -> Vec<usize> {
        self.iter().collect()
    }
}

/// Ascending iterator over set fragment indexes in a [`FragmentSet`].
pub(super) struct FragmentSetIter {
    words: [u64; WORD_COUNT],
    word_idx: usize,
}

impl Iterator for FragmentSetIter {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        while self.word_idx < WORD_COUNT {
            let word = self.words[self.word_idx];
            if word != 0 {
                let bit = word.trailing_zeros() as usize;
                self.words[self.word_idx] = word & (word - 1);
                return Some(self.word_idx * BITS_PER_WORD + bit);
            }
            self.word_idx += 1;
        }
        None
    }
}
