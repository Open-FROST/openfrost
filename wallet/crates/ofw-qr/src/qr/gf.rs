//! Finite field arithmetic over GF(256) with primitive polynomial `0x11D` (ISO/IEC 18004,
//! section 7.5.2).

const PRIMITIVE_POLY: u16 = 0x11D;
const FIELD_ORDER: usize = 255;

const TABLES: ([u8; 512], [u8; 256]) = build_tables();
const EXP: [u8; 512] = TABLES.0;
const LOG: [u8; 256] = TABLES.1;

/// Builds antilog (`EXP`, doubled to skip modulo on products) and log (`LOG`) tables at compile
/// time.
const fn build_tables() -> ([u8; 512], [u8; 256]) {
    let mut exp = [0u8; 512];
    let mut log = [0u8; 256];
    let mut val: u16 = 1;
    let mut i = 0;
    while i < FIELD_ORDER {
        exp[i] = val as u8;
        exp[i + FIELD_ORDER] = val as u8;
        log[val as usize] = i as u8;
        val <<= 1;
        if val >= 256 {
            val ^= PRIMITIVE_POLY;
        }
        i += 1;
    }
    exp[510] = exp[0];
    exp[511] = exp[1];
    (exp, log)
}

/// Multiplies two elements of GF(256).
pub(crate) fn mul(a: u8, b: u8) -> u8 {
    if a == 0 || b == 0 {
        return 0;
    }
    let idx = usize::from(LOG[usize::from(a)]) + usize::from(LOG[usize::from(b)]);
    EXP[idx]
}

/// Divides `a` by `b` in GF(256), returning `None` when `b` is zero.
#[allow(dead_code)] // Used by the Reed-Solomon decoder in `scan`.
pub(crate) fn div(a: u8, b: u8) -> Option<u8> {
    if b == 0 {
        return None;
    }
    if a == 0 {
        return Some(0);
    }
    let idx = usize::from(LOG[usize::from(a)]) + FIELD_ORDER - usize::from(LOG[usize::from(b)]);
    Some(EXP[idx])
}

/// Returns the multiplicative inverse of `a` in GF(256), or `None` for zero.
#[allow(dead_code)] // Used by the Reed-Solomon decoder in `scan`.
pub(crate) fn inv(a: u8) -> Option<u8> {
    if a == 0 {
        return None;
    }
    Some(EXP[FIELD_ORDER - usize::from(LOG[usize::from(a)])])
}

/// Returns `alpha^exp` in GF(256), where `alpha = 2`.
pub(crate) fn pow_alpha(exp: usize) -> u8 {
    EXP[exp % FIELD_ORDER]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_powers_generate_all_nonzero_elements() {
        let mut seen = [false; 256];
        for exp in 0..255 {
            let val = pow_alpha(exp);
            assert_ne!(val, 0);
            assert!(!seen[usize::from(val)], "duplicate element at alpha^{exp}");
            seen[usize::from(val)] = true;
        }
        assert_eq!(pow_alpha(0), 1);
        assert_eq!(pow_alpha(8), 0x1D);
        assert_eq!(pow_alpha(255), 1);
    }

    #[test]
    fn mul_and_div_obey_field_identities() {
        assert_eq!(inv(0), None);
        assert_eq!(div(5, 0), None);
        assert_eq!(div(0, 5), Some(0));
        for a in 1u8..=255 {
            let a_inv = inv(a).unwrap();
            assert_eq!(mul(a, a_inv), 1);
            assert_eq!(div(a, a), Some(1));
        }
        assert_eq!(mul(0x53, 0xCA), mul(0xCA, 0x53));
        assert_eq!(div(mul(0x53, 0xCA), 0xCA), Some(0x53));
    }
}
