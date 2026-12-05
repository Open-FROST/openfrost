//! This module checks dimensions before allocating pixel or coverage buffers.

/// This is the largest side in pixels, which leaves room for an 8K display.
pub const MAX_SIDE: u32 = 16_384;

/// This is the largest area in pixels, which fits an 8K display and caps each four-byte pixel
/// or coverage accumulation buffer at 256 MiB.
pub const MAX_PIXELS: usize = 1 << 26;

pub(crate) fn pixel_count(width: u32, height: u32) -> Option<usize> {
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return None;
    }
    let len = (width as usize).checked_mul(height as usize)?;
    (len <= MAX_PIXELS).then_some(len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_area_limit_is_inclusive_and_fits_an_8k_display() {
        assert_eq!(pixel_count(7_680, 4_320), Some(33_177_600));
        assert_eq!(pixel_count(MAX_SIDE, 4_096), Some(MAX_PIXELS));
        assert_eq!(pixel_count(4_096, MAX_SIDE), Some(MAX_PIXELS));
        assert_eq!(pixel_count(MAX_SIDE, 4_097), None);
        assert_eq!(pixel_count(4_097, MAX_SIDE), None);
    }
}
