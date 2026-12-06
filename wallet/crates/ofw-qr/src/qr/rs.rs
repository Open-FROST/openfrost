//! Systematic Reed-Solomon encoding over GF(256) with generator roots `alpha^0..alpha^(n-1)`
//! (ISO/IEC 18004, section 7.5.2 and Annex A).

use super::gf;

/// Builds the monic generator polynomial's lower `ec_count` coefficients, highest degree first.
fn generator(ec_count: usize) -> Vec<u8> {
    let mut poly = Vec::with_capacity(ec_count + 1);
    poly.push(1);
    for i in 0..ec_count {
        let root = gf::pow_alpha(i);
        let mut next = vec![0u8; poly.len() + 1];
        for (j, &coeff) in poly.iter().enumerate() {
            if let Some(slot) = next.get_mut(j) {
                *slot ^= coeff;
            }
            if let Some(slot) = next.get_mut(j + 1) {
                *slot ^= gf::mul(coeff, root);
            }
        }
        poly = next;
    }
    poly.drain(0..1);
    poly
}

/// Computes `ec_count` Reed-Solomon error-correction bytes for `data`.
#[allow(dead_code)] // Wired into block interleaving in the next commit.
pub(crate) fn encode(data: &[u8], ec_count: usize) -> Vec<u8> {
    let gen = generator(ec_count);
    let mut rem = vec![0u8; ec_count];
    for &byte in data {
        let Some(&head) = rem.first() else {
            break;
        };
        let factor = byte ^ head;
        rem.rotate_left(1);
        if let Some(last) = rem.last_mut() {
            *last = 0;
        }
        if factor != 0 {
            for (r, &g) in rem.iter_mut().zip(&gen) {
                *r ^= gf::mul(g, factor);
            }
        }
    }
    rem
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval_poly(coeffs: &[u8], x: u8) -> u8 {
        coeffs.iter().fold(0u8, |acc, &c| gf::mul(acc, x) ^ c)
    }

    // Vectors from ZXing's `EncoderTestCase.testGenerateECBytes`
    // (commit f9e9b43b48aeccadda7be770bacba2a9e2d247ca), sourced from swetake.com.
    #[test]
    fn zxing_reed_solomon_vectors() {
        let cases: &[(&[u8], &[u8])] = &[
            (
                &[32, 65, 205, 69, 41, 220, 46, 128, 236],
                &[
                    42, 159, 74, 221, 244, 169, 239, 150, 138, 70, 237, 85, 224, 96, 74, 219, 61,
                ],
            ),
            (
                &[
                    67, 70, 22, 38, 54, 70, 86, 102, 118, 134, 150, 166, 182, 198, 214,
                ],
                &[
                    175, 80, 155, 64, 178, 45, 214, 233, 65, 209, 12, 155, 117, 31, 140, 214, 27,
                    187,
                ],
            ),
            // High-order zero coefficient case.
            (
                &[32, 49, 205, 69, 42, 20, 0, 236, 17],
                &[
                    0, 3, 130, 179, 194, 0, 55, 211, 110, 79, 98, 72, 170, 96, 211, 137, 213,
                ],
            ),
        ];

        for &(data, expected) in cases {
            let ec = encode(data, expected.len());
            assert_eq!(ec, expected);
            let mut codeword = data.to_vec();
            codeword.extend_from_slice(&ec);
            for i in 0..expected.len() {
                assert_eq!(eval_poly(&codeword, gf::pow_alpha(i)), 0);
            }
        }
    }
}
