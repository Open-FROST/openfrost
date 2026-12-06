//! Reed-Solomon error correction over GF(256) using syndromes, Berlekamp-Massey, Chien search and
//! Forney's algorithm (ISO/IEC 18004, section 7.5.2).

use crate::qr::gf;

const MAX_CODEWORD_LEN: usize = 255;

fn compute_syndromes(codeword: &[u8], ec_count: usize) -> Vec<u8> {
    let mut syndromes = Vec::with_capacity(ec_count);
    for i in 0..ec_count {
        let root = gf::pow_alpha(i);
        let value = codeword
            .iter()
            .fold(0u8, |acc, &byte| gf::mul(acc, root) ^ byte);
        syndromes.push(value);
    }
    syndromes
}

fn add_scaled_shifted(dst: &mut Vec<u8>, src: &[u8], factor: u8, shift: usize) {
    let needed = src.len() + shift;
    if dst.len() < needed {
        dst.resize(needed, 0);
    }
    for (i, &coeff) in src.iter().enumerate() {
        if let Some(slot) = dst.get_mut(i + shift) {
            *slot ^= gf::mul(factor, coeff);
        }
    }
}

fn discrepancy(locator: &[u8], syndromes: &[u8], lfsr: usize, step: usize) -> u8 {
    let mut disc = syndromes.get(step).copied().unwrap_or(0);
    for i in 1..=lfsr {
        let coeff = locator.get(i).copied().unwrap_or(0);
        let prev_s = syndromes.get(step - i).copied().unwrap_or(0);
        disc ^= gf::mul(coeff, prev_s);
    }
    disc
}

fn validate_locator(mut locator: Vec<u8>, lfsr: usize, ec_count: usize) -> Option<Vec<u8>> {
    while locator.last() == Some(&0) {
        locator.pop();
    }
    let deg = locator.len().checked_sub(1)?;
    if deg == 0 || deg != lfsr || deg > ec_count / 2 {
        return None;
    }
    Some(locator)
}

fn berlekamp_massey(syndromes: &[u8]) -> Option<Vec<u8>> {
    let mut c = vec![1u8];
    let mut b = vec![1u8];
    let mut lfsr = 0usize;
    let mut shift = 1usize;
    let mut prev_disc = 1u8;
    for k in 0..syndromes.len() {
        let disc = discrepancy(&c, syndromes, lfsr, k);
        if disc == 0 {
            shift += 1;
            continue;
        }
        let old_c = c.clone();
        let factor = gf::div(disc, prev_disc)?;
        add_scaled_shifted(&mut c, &b, factor, shift);
        if 2 * lfsr <= k {
            lfsr = k + 1 - lfsr;
            b = old_c;
            prev_disc = disc;
            shift = 1;
        } else {
            shift += 1;
        }
    }
    validate_locator(c, lfsr, syndromes.len())
}

fn eval_ascending(poly: &[u8], x: u8) -> u8 {
    let mut acc = 0u8;
    for &coeff in poly.iter().rev() {
        acc = gf::mul(acc, x) ^ coeff;
    }
    acc
}

fn eval_formal_derivative(locator: &[u8], x: u8) -> u8 {
    let mut acc = 0u8;
    let mut power = 1u8;
    let x_sq = gf::mul(x, x);
    let mut i = 1;
    while i < locator.len() {
        let coeff = locator.get(i).copied().unwrap_or(0);
        acc ^= gf::mul(coeff, power);
        power = gf::mul(power, x_sq);
        i += 2;
    }
    acc
}

fn chien_search(locator: &[u8], codeword_len: usize) -> Option<Vec<(usize, u8, u8)>> {
    let deg = locator.len().checked_sub(1)?;
    let mut roots = Vec::with_capacity(deg);
    for pos in 0..codeword_len {
        let power = codeword_len - 1 - pos;
        let x_val = gf::pow_alpha(power);
        let x_inv = gf::inv(x_val)?;
        if eval_ascending(locator, x_inv) == 0 {
            roots.push((pos, x_val, x_inv));
        }
    }
    if roots.len() != deg {
        return None;
    }
    Some(roots)
}

fn error_evaluator(syndromes: &[u8], locator: &[u8], ec_count: usize) -> Vec<u8> {
    let mut omega = vec![0u8; ec_count];
    for (i, &s) in syndromes.iter().enumerate() {
        for (j, &l) in locator.iter().enumerate() {
            if let Some(slot) = omega.get_mut(i + j) {
                *slot ^= gf::mul(s, l);
            }
        }
    }
    omega
}

fn apply_forney(
    codeword: &mut [u8],
    locator: &[u8],
    omega: &[u8],
    roots: &[(usize, u8, u8)],
) -> bool {
    for &(pos, x_val, x_inv) in roots {
        let num = eval_ascending(omega, x_inv);
        let den = eval_formal_derivative(locator, x_inv);
        let Some(quot) = gf::div(num, den) else {
            return false;
        };
        // Generator roots start at alpha^0, so Forney's magnitude carries a factor of X_r.
        let mag = gf::mul(x_val, quot);
        let Some(slot) = codeword.get_mut(pos) else {
            return false;
        };
        *slot ^= mag;
    }
    true
}

/// Attempts to correct `codeword` in place given `ec_count` trailing parity bytes. Returns `true`
/// only when every syndrome is zero after correction.
pub(crate) fn correct(codeword: &mut [u8], ec_count: usize) -> bool {
    if ec_count == 0 || codeword.len() <= ec_count || codeword.len() > MAX_CODEWORD_LEN {
        return false;
    }
    let syndromes = compute_syndromes(codeword, ec_count);
    if syndromes.iter().all(|&s| s == 0) {
        return true;
    }
    let Some(locator) = berlekamp_massey(&syndromes) else {
        return false;
    };
    let Some(roots) = chien_search(&locator, codeword.len()) else {
        return false;
    };
    let omega = error_evaluator(&syndromes, &locator, ec_count);
    if !apply_forney(codeword, &locator, &omega, &roots) {
        return false;
    }
    compute_syndromes(codeword, ec_count)
        .iter()
        .all(|&s| s == 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qr::rs;

    #[test]
    fn corrects_up_to_t_errors_and_refuses_more() {
        let data = b"OPENFROST-REED-SOLOMON-CHECK";
        let ec_count = 16; // t = 8 correctable byte errors.
        let mut clean = data.to_vec();
        clean.extend_from_slice(&rs::encode(data, ec_count));

        let mut ok = clean.clone();
        assert!(correct(&mut ok, ec_count));
        assert_eq!(ok, clean);

        let mut corrupted = clean.clone();
        for (i, pos) in [0, 3, 7, 12, 19, 27, 33, 43].into_iter().enumerate() {
            corrupted[pos] ^= (0x11u8).wrapping_mul(i as u8 + 1);
        }
        assert!(correct(&mut corrupted, ec_count));
        assert_eq!(corrupted, clean);

        let mut too_many = clean.clone();
        for (i, pos) in [0, 2, 5, 9, 14, 20, 26, 32, 40].into_iter().enumerate() {
            too_many[pos] ^= (0x23u8).wrapping_mul(i as u8 + 1);
        }
        assert!(!correct(&mut too_many, ec_count));
    }
}
