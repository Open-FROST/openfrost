//! Deterministic fragment chooser, Fisher-Yates shuffle and byte-slice XOR.

use super::bitset::FragmentSet;
use super::sampler::RandomSampler;
use super::xoshiro256::Xoshiro256;

/// Performs a bc-ur Fisher-Yates shuffle, stopping once `count` items have been chosen.
#[cfg(test)]
pub(super) fn shuffled_take<T: Clone>(items: &[T], rng: &mut Xoshiro256, count: usize) -> Vec<T> {
    let take = count.min(items.len());
    let mut remaining = items.to_vec();
    let mut result = Vec::with_capacity(take);
    while result.len() < take {
        let last = (remaining.len() - 1) as u64;
        let index = rng.next_int(0, last) as usize;
        result.push(remaining.remove(index));
    }
    result
}

#[cfg(test)]
pub(super) fn shuffled<T: Clone>(items: &[T], rng: &mut Xoshiro256) -> Vec<T> {
    shuffled_take(items, rng, items.len())
}

#[cfg(test)]
pub(super) fn choose_degree(seq_len: usize, rng: &mut Xoshiro256) -> usize {
    RandomSampler::for_degree(seq_len).next(rng) + 1
}

/// Chooses the fragment set for `(seq_num, seq_len, checksum)` using a prebuilt degree sampler.
pub(super) fn choose_fragments_with_sampler(
    seq_num: u32,
    seq_len: usize,
    checksum: u32,
    sampler: &RandomSampler,
) -> FragmentSet {
    if seq_len == 0 {
        return FragmentSet::empty();
    }
    if seq_num >= 1 && (seq_num as usize) <= seq_len {
        return FragmentSet::single((seq_num - 1) as usize);
    }
    let mut rng = Xoshiro256::from_seq_and_checksum(seq_num, checksum);
    let degree = (sampler.next(&mut rng) + 1).min(seq_len);
    let mut remaining: Vec<usize> = (0..seq_len).collect();
    let mut chosen = FragmentSet::empty();
    // Stopping after `degree` picks matches bc-ur because later picks don't change the prefix.
    for _ in 0..degree {
        let last = (remaining.len() - 1) as u64;
        let index = rng.next_int(0, last) as usize;
        chosen.insert(remaining.remove(index));
    }
    chosen
}

#[cfg(test)]
pub(super) fn choose_fragments(seq_num: u32, seq_len: usize, checksum: u32) -> FragmentSet {
    let sampler = RandomSampler::for_degree(seq_len);
    choose_fragments_with_sampler(seq_num, seq_len, checksum, &sampler)
}

/// XORs each byte of `source` into the matching byte of `target`.
pub(super) fn xor_into(target: &mut [u8], source: &[u8]) {
    for (dst, &src) in target.iter_mut().zip(source.iter()) {
        *dst ^= src;
    }
}
