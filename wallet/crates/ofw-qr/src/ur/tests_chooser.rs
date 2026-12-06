//! Unit tests for Xoshiro256**, RandomSampler, Fisher-Yates shuffle, degree selection,
//! fragment selection and buffer XOR.
//!
//! Vectors from Blockchain Commons' bc-ur, test/test.cpp, commit
//! 4479fb81b2350ae8bafa042a5572b9c64c2c32ca.

use super::bitset::FragmentSet;
use super::chooser::{choose_degree, choose_fragments, shuffled, xor_into};
use super::crc32::crc32;
use super::sampler::RandomSampler;
use super::xoshiro256::Xoshiro256;
use super::MAX_FRAGMENTS;

pub(super) fn make_message(len: usize, seed: &str) -> Vec<u8> {
    Xoshiro256::from_str(seed).next_data(len)
}

pub(super) fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0f)]));
    }
    out
}

#[test]
fn test_rng_1() {
    let mut rng = Xoshiro256::from_str("Wolf");
    let numbers: Vec<u64> = (0..100).map(|_| rng.next() % 100).collect();
    let expected: [u64; 100] = [
        42, 81, 85, 8, 82, 84, 76, 73, 70, 88, 2, 74, 40, 48, 77, 54, 88, 7, 5, 88, 37, 25, 82, 13,
        69, 59, 30, 39, 11, 82, 19, 99, 45, 87, 30, 15, 32, 22, 89, 44, 92, 77, 29, 78, 4, 92, 44,
        68, 92, 69, 1, 42, 89, 50, 37, 84, 63, 34, 32, 3, 17, 62, 40, 98, 82, 89, 24, 43, 85, 39,
        15, 3, 99, 29, 20, 42, 27, 10, 85, 66, 50, 35, 69, 70, 70, 74, 30, 13, 72, 54, 11, 5, 70,
        55, 91, 52, 10, 43, 43, 52,
    ];
    assert_eq!(numbers, expected);
}

#[test]
fn test_rng_2() {
    let checksum = crc32(b"Wolf");
    let mut rng = Xoshiro256::from_crc32(checksum);
    let numbers: Vec<u64> = (0..100).map(|_| rng.next() % 100).collect();
    let expected: [u64; 100] = [
        88, 44, 94, 74, 0, 99, 7, 77, 68, 35, 47, 78, 19, 21, 50, 15, 42, 36, 91, 11, 85, 39, 64,
        22, 57, 11, 25, 12, 1, 91, 17, 75, 29, 47, 88, 11, 68, 58, 27, 65, 21, 54, 47, 54, 73, 83,
        23, 58, 75, 27, 26, 15, 60, 36, 30, 21, 55, 57, 77, 76, 75, 47, 53, 76, 9, 91, 14, 69, 3,
        95, 11, 73, 20, 99, 68, 61, 3, 98, 36, 98, 56, 65, 14, 80, 74, 57, 63, 68, 51, 56, 24, 39,
        53, 80, 57, 51, 81, 3, 1, 30,
    ];
    assert_eq!(numbers, expected);
}

#[test]
fn test_rng_3() {
    let mut rng = Xoshiro256::from_str("Wolf");
    let numbers: Vec<u64> = (0..100).map(|_| rng.next_int(1, 10)).collect();
    let expected: [u64; 100] = [
        6, 5, 8, 4, 10, 5, 7, 10, 4, 9, 10, 9, 7, 7, 1, 1, 2, 9, 9, 2, 6, 4, 5, 7, 8, 5, 4, 2, 3,
        8, 7, 4, 5, 1, 10, 9, 3, 10, 2, 6, 8, 5, 7, 9, 3, 1, 5, 2, 7, 1, 4, 4, 4, 4, 9, 4, 5, 5, 6,
        9, 5, 1, 2, 8, 3, 3, 2, 8, 4, 3, 2, 1, 10, 8, 9, 3, 10, 8, 5, 5, 6, 7, 10, 5, 8, 9, 4, 6,
        4, 2, 10, 2, 1, 7, 9, 6, 7, 4, 2, 5,
    ];
    assert_eq!(numbers, expected);
}

#[test]
fn test_random_sampler() {
    let sampler = RandomSampler::new(&[1.0, 2.0, 4.0, 8.0]);
    let mut rng = Xoshiro256::from_str("Wolf");
    let samples: Vec<usize> = (0..500).map(|_| sampler.next(&mut rng)).collect();
    let expected: [usize; 500] = [
        3, 3, 3, 3, 3, 3, 3, 0, 2, 3, 3, 3, 3, 1, 2, 2, 1, 3, 3, 2, 3, 3, 1, 1, 2, 1, 1, 3, 1, 3,
        1, 2, 0, 2, 1, 0, 3, 3, 3, 1, 3, 3, 3, 3, 1, 3, 2, 3, 2, 2, 3, 3, 3, 3, 2, 3, 3, 0, 3, 3,
        3, 3, 1, 2, 3, 3, 2, 2, 2, 1, 2, 2, 1, 2, 3, 1, 3, 0, 3, 2, 3, 3, 3, 3, 3, 3, 3, 3, 2, 3,
        1, 3, 3, 2, 0, 2, 2, 3, 1, 1, 2, 3, 2, 3, 3, 3, 3, 2, 3, 3, 3, 3, 3, 2, 3, 1, 2, 1, 1, 3,
        1, 3, 2, 2, 3, 3, 3, 1, 3, 3, 3, 3, 3, 3, 3, 3, 2, 3, 2, 3, 3, 1, 2, 3, 3, 1, 3, 2, 3, 3,
        3, 2, 3, 1, 3, 0, 3, 2, 1, 1, 3, 1, 3, 2, 3, 3, 3, 3, 2, 0, 3, 3, 1, 3, 0, 2, 1, 3, 3, 1,
        1, 3, 1, 2, 3, 3, 3, 0, 2, 3, 2, 0, 1, 3, 3, 3, 2, 2, 2, 3, 3, 3, 3, 3, 2, 3, 3, 3, 3, 2,
        3, 3, 2, 0, 2, 3, 3, 3, 3, 2, 1, 1, 1, 2, 1, 3, 3, 3, 2, 2, 3, 3, 1, 2, 3, 0, 3, 2, 3, 3,
        3, 3, 0, 2, 2, 3, 2, 2, 3, 3, 3, 3, 1, 3, 2, 3, 3, 3, 3, 3, 2, 2, 3, 1, 3, 0, 2, 1, 3, 3,
        3, 3, 3, 3, 3, 3, 1, 3, 3, 3, 3, 2, 2, 2, 3, 1, 1, 3, 2, 2, 0, 3, 2, 1, 2, 1, 0, 3, 3, 3,
        2, 2, 3, 2, 1, 2, 0, 0, 3, 3, 2, 3, 3, 2, 3, 3, 3, 3, 3, 2, 2, 2, 3, 3, 3, 3, 3, 1, 1, 3,
        2, 2, 3, 1, 1, 0, 1, 3, 2, 3, 3, 2, 3, 3, 2, 3, 3, 2, 2, 2, 2, 3, 2, 2, 2, 2, 2, 1, 2, 3,
        3, 2, 2, 2, 2, 3, 3, 2, 0, 2, 1, 3, 3, 3, 3, 0, 3, 3, 3, 3, 2, 2, 3, 1, 3, 3, 3, 2, 3, 3,
        3, 2, 3, 3, 3, 3, 2, 3, 2, 1, 3, 3, 3, 3, 2, 2, 0, 1, 2, 3, 2, 0, 3, 3, 3, 3, 3, 3, 1, 3,
        3, 2, 3, 2, 2, 3, 3, 3, 3, 3, 2, 2, 3, 3, 2, 2, 2, 1, 3, 3, 3, 3, 1, 2, 3, 2, 3, 3, 2, 3,
        2, 3, 3, 3, 2, 3, 1, 2, 3, 2, 1, 1, 3, 3, 2, 3, 3, 2, 3, 3, 0, 0, 1, 3, 3, 2, 3, 3, 3, 3,
        1, 3, 3, 0, 3, 2, 3, 3, 1, 3, 3, 3, 3, 3, 3, 3, 0, 3, 3, 2,
    ];
    assert_eq!(samples, expected);
}

#[test]
fn test_shuffle() {
    let mut rng = Xoshiro256::from_str("Wolf");
    let values = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
    let result: Vec<Vec<i32>> = (0..10).map(|_| shuffled(&values, &mut rng)).collect();
    let expected: [[i32; 10]; 10] = [
        [6, 4, 9, 3, 10, 5, 7, 8, 1, 2],
        [10, 8, 6, 5, 1, 2, 3, 9, 7, 4],
        [6, 4, 5, 8, 9, 3, 2, 1, 7, 10],
        [7, 3, 5, 1, 10, 9, 4, 8, 2, 6],
        [8, 5, 7, 10, 2, 1, 4, 3, 9, 6],
        [4, 3, 5, 6, 10, 2, 7, 8, 9, 1],
        [5, 1, 3, 9, 4, 6, 2, 10, 7, 8],
        [2, 1, 10, 8, 9, 4, 7, 6, 3, 5],
        [6, 7, 10, 4, 8, 9, 2, 3, 1, 5],
        [10, 2, 1, 7, 9, 5, 6, 3, 4, 8],
    ];
    for (got, want) in result.iter().zip(expected.iter()) {
        assert_eq!(got.as_slice(), want.as_slice());
    }
}

#[test]
fn test_choose_degree() {
    let degrees: Vec<usize> = (1..=200)
        .map(|nonce| {
            let mut rng = Xoshiro256::from_str(&format!("Wolf-{nonce}"));
            choose_degree(11, &mut rng)
        })
        .collect();
    let expected: [usize; 200] = [
        11, 3, 6, 5, 2, 1, 2, 11, 1, 3, 9, 10, 10, 4, 2, 1, 1, 2, 1, 1, 5, 2, 4, 10, 3, 2, 1, 1, 3,
        11, 2, 6, 2, 9, 9, 2, 6, 7, 2, 5, 2, 4, 3, 1, 6, 11, 2, 11, 3, 1, 6, 3, 1, 4, 5, 3, 6, 1,
        1, 3, 1, 2, 2, 1, 4, 5, 1, 1, 9, 1, 1, 6, 4, 1, 5, 1, 2, 2, 3, 1, 1, 5, 2, 6, 1, 7, 11, 1,
        8, 1, 5, 1, 1, 2, 2, 6, 4, 10, 1, 2, 5, 5, 5, 1, 1, 4, 1, 1, 1, 3, 5, 5, 5, 1, 4, 3, 3, 5,
        1, 11, 3, 2, 8, 1, 2, 1, 1, 4, 5, 2, 1, 1, 1, 5, 6, 11, 10, 7, 4, 7, 1, 5, 3, 1, 1, 9, 1,
        2, 5, 5, 2, 2, 3, 10, 1, 3, 2, 3, 3, 1, 1, 2, 1, 3, 2, 2, 1, 3, 8, 4, 1, 11, 6, 3, 1, 1, 1,
        1, 1, 3, 1, 2, 1, 10, 1, 1, 8, 2, 7, 1, 2, 1, 9, 2, 10, 2, 1, 3, 4, 10,
    ];
    assert_eq!(degrees, expected);
}

#[test]
fn test_choose_fragments() {
    let message = make_message(1024, "Wolf");
    let checksum = crc32(&message);
    let fragment_indexes: Vec<Vec<usize>> = (1..=30u32)
        .map(|seq_num| choose_fragments(seq_num, 11, checksum).to_vec())
        .collect();
    let expected: [&[usize]; 30] = [
        &[0],
        &[1],
        &[2],
        &[3],
        &[4],
        &[5],
        &[6],
        &[7],
        &[8],
        &[9],
        &[10],
        &[9],
        &[2, 5, 6, 8, 9, 10],
        &[8],
        &[1, 5],
        &[1],
        &[0, 2, 4, 5, 8, 10],
        &[5],
        &[2],
        &[2],
        &[0, 1, 3, 4, 5, 7, 9, 10],
        &[0, 1, 2, 3, 5, 6, 8, 9, 10],
        &[0, 2, 4, 5, 7, 8, 9, 10],
        &[3, 5],
        &[4],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
        &[0, 1, 3, 4, 5, 6, 7, 9, 10],
        &[6],
        &[5, 6],
        &[7],
    ];
    for (got, want) in fragment_indexes.iter().zip(expected.iter()) {
        assert_eq!(got.as_slice(), *want);
    }
}

#[test]
fn test_xor() {
    let mut rng = Xoshiro256::from_str("Wolf");
    let data1 = rng.next_data(10);
    assert_eq!(hex_encode(&data1), "916ec65cf77cadf55cd7");
    let data2 = rng.next_data(10);
    assert_eq!(hex_encode(&data2), "f9cda1a1030026ddd42e");
    let mut data3 = data1.clone();
    xor_into(&mut data3, &data2);
    assert_eq!(hex_encode(&data3), "68a367fdf47c8b2888f9");
    xor_into(&mut data3, &data1);
    assert_eq!(data3, data2);
}

#[test]
fn test_clamping_when_next_double_rounds_to_one() {
    // Choose s[1] so `rotl(s[1] * 5, 7) * 9 == u64::MAX`, which makes `next_double() == 1.0`.
    let inv9 = 0x8e38_e38e_38e3_8e39u64;
    let inv5 = 0xcccc_cccc_cccc_cccdu64;
    let s1 = u64::MAX
        .wrapping_mul(inv9)
        .rotate_right(7)
        .wrapping_mul(inv5);

    let mut check_rng = Xoshiro256::from_state([0, s1, 0, 1]);
    assert_eq!(check_rng.next(), u64::MAX);

    let mut double_rng = Xoshiro256::from_state([0, s1, 0, 1]);
    assert_eq!(double_rng.next_double(), 1.0);

    let mut int_rng = Xoshiro256::from_state([0, s1, 0, 1]);
    assert_eq!(int_rng.next_int(1, 10), 10);

    let sampler = RandomSampler::new(&[1.0, 2.0, 4.0, 8.0]);
    assert!(sampler.select(1.0, 0.0) < 4);
    assert!(sampler.select(1.0, 1.0) < 4);
}

#[test]
fn test_fragment_set_operations() {
    let mut a = FragmentSet::empty();
    a.insert(0);
    a.insert(63);
    a.insert(64);
    a.insert(MAX_FRAGMENTS - 1);
    assert_eq!(a.len(), 4);
    assert!(!a.is_simple());
    assert_eq!(a.single_index(), None);
    assert_eq!(a.to_vec(), vec![0, 63, 64, MAX_FRAGMENTS - 1]);

    let b = FragmentSet::single(64);
    assert!(b.is_simple());
    assert_eq!(b.single_index(), Some(64));
    assert!(b.is_strict_subset(&a));
    assert!(!a.is_strict_subset(&a));
    assert!(!a.is_strict_subset(&b));

    let diff = a.difference(&b);
    assert_eq!(diff.to_vec(), vec![0, 63, MAX_FRAGMENTS - 1]);
    assert_eq!(a.intersection(&b), b);
}
