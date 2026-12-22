//! Adaptive local-mean binarization using an integer integral image.

use super::frame::WorkImage;
use zeroize::Zeroizing;

const MIN_HALF_WINDOW: usize = 4;
const MAX_HALF_WINDOW: usize = 120;
const MEAN_PCT: u32 = 86;
const MIN_BIAS: u32 = 8;

/// Binary grayscale mask (`1` = dark, `0` = light).
pub(crate) struct BinaryImage {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) dark: Zeroizing<Vec<u8>>,
}

impl BinaryImage {
    pub(crate) fn is_dark(&self, x: usize, y: usize) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        self.dark.get(y * self.width + x).copied().unwrap_or(0) != 0
    }

    pub(crate) fn has_any_dark(&self) -> bool {
        self.dark.contains(&1)
    }

    /// Runs a single linear 3x3 majority filter to erase isolated salt-and-pepper pixel flips.
    pub(crate) fn despeckle_3x3(&self) -> Self {
        let (w, h) = (self.width, self.height);
        let mut out = self.dark.clone();
        if w >= 3 && h >= 3 {
            for y in 1..(h - 1) {
                despeckle_row(
                    &self.dark[(y - 1) * w..y * w],
                    &self.dark[y * w..(y + 1) * w],
                    &self.dark[(y + 1) * w..(y + 2) * w],
                    &mut out[y * w..(y + 1) * w],
                );
            }
        }
        Self {
            width: w,
            height: h,
            dark: out,
        }
    }
}

fn despeckle_row(above: &[u8], mid: &[u8], below: &[u8], dst: &mut [u8]) {
    for x in 1..(dst.len() - 1) {
        let sum = above[x - 1]
            + above[x]
            + above[x + 1]
            + mid[x - 1]
            + mid[x]
            + mid[x + 1]
            + below[x - 1]
            + below[x]
            + below[x + 1];
        dst[x] = u8::from(sum >= 5);
    }
}

/// Builds a `(w + 1) x (h + 1)` summed-area table. The working image holds at most
/// `1_920 * 1_080` pixels, so the maximum sum is `528_768_000 < u32::MAX`.
fn build_integral(img: &WorkImage<'_>) -> Zeroizing<Vec<u32>> {
    let w = img.width();
    let h = img.height();
    let sat_w = w + 1;
    let mut sat = Zeroizing::new(vec![0u32; sat_w * (h + 1)]);
    for y in 0..h {
        let Some(row) = img.row(y) else {
            continue;
        };
        let (above, rest) = sat.split_at_mut((y + 1) * sat_w);
        let prev = &above[y * sat_w..];
        let curr = &mut rest[..sat_w];
        let mut row_sum = 0u32;
        for (x, &px) in row.iter().enumerate() {
            row_sum += u32::from(px);
            curr[x + 1] = prev[x + 1] + row_sum;
        }
    }
    sat
}

fn threshold_row(
    in_row: &[u8],
    top: &[u32],
    bot: &[u32],
    out_row: &mut [u8],
    half: usize,
    y_span: u32,
) {
    let w = in_row.len();
    for (x, (&px, out)) in in_row.iter().zip(out_row.iter_mut()).enumerate() {
        let x0 = x.saturating_sub(half);
        let x1 = (x + half + 1).min(w);
        let sum = bot[x1] + top[x0] - top[x1] - bot[x0];
        let count = (x1 - x0) as u32 * y_span;
        let mean = sum / count;
        let thresh = (mean * MEAN_PCT / 100).min(mean.saturating_sub(MIN_BIAS));
        if u32::from(px) < thresh {
            *out = 1;
        }
    }
}

/// Binarizes `img` with an adaptive local-mean window about an eighth of the shorter side.
pub(crate) fn binarize(img: &WorkImage<'_>) -> BinaryImage {
    let w = img.width();
    let h = img.height();
    let sat = build_integral(img);
    let sat_w = w + 1;
    let half = (w.min(h) / 16).clamp(MIN_HALF_WINDOW, MAX_HALF_WINDOW);
    let mut dark = Zeroizing::new(vec![0u8; w * h]);
    for y in 0..h {
        let Some(in_row) = img.row(y) else {
            continue;
        };
        let y0 = y.saturating_sub(half);
        let y1 = (y + half + 1).min(h);
        let top = &sat[y0 * sat_w..(y0 + 1) * sat_w];
        let bot = &sat[y1 * sat_w..(y1 + 1) * sat_w];
        let out_row = &mut dark[y * w..(y + 1) * w];
        threshold_row(in_row, top, bot, out_row, half, (y1 - y0) as u32);
    }
    BinaryImage {
        width: w,
        height: h,
        dark,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::frame::Frame;

    #[test]
    fn full_frame_copies_have_wipe_guards() {
        fn guarded(_: &impl zeroize::ZeroizeOnDrop) {}

        let pixels = vec![70; 2_000];
        let frame = Frame::new(&pixels, 2_000, 1, 2_000).unwrap();
        let work = WorkImage::from_frame(&frame);
        let WorkImage::Owned { pixels, .. } = &work else {
            panic!("expected a downsampled copy");
        };
        guarded(pixels);
        let sums = build_integral(&work);
        assert!(sums.iter().any(|&value| value > 0));
        guarded(&sums);
        let binary = binarize(&work);
        guarded(&binary.dark);
        guarded(&binary.despeckle_3x3().dark);
    }

    #[test]
    fn flat_frames_produce_no_dark_noise() {
        for level in [0u8, 128, 255] {
            let buf = vec![level; 64 * 64];
            let frame = Frame::new(&buf, 64, 64, 64).unwrap();
            let bin = binarize(&WorkImage::from_frame(&frame));
            assert!(bin.dark.iter().all(|&b| b == 0), "flat level {level}");
        }
    }

    #[test]
    fn separates_low_contrast_and_gradient_stripes() {
        let w = 80;
        let h = 80;
        let mut buf = vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                let base = 40 + (x * 120 / w) as u8;
                let dark = (x / 4 + y / 4) % 2 == 0;
                buf[y * w + x] = if dark { base } else { base + 70 };
            }
        }
        let frame = Frame::new(&buf, w, h, w).unwrap();
        let bin = binarize(&WorkImage::from_frame(&frame));
        for y in (2..h).step_by(4) {
            for x in (2..w).step_by(4) {
                let expect_dark = (x / 4 + y / 4) % 2 == 0;
                assert_eq!(bin.is_dark(x, y), expect_dark, "({x}, {y})");
            }
        }
    }
}
