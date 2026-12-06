//! Test-only grayscale QR renderer, deterministic noise generator and image transforms for the
//! `scan*` integration tests.

#![allow(dead_code)]

use ofw_qr::qr::{QrCode, QUIET_ZONE};

/// Simple deterministic xorshift64 generator so frame tests never touch OS randomness.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// Returns a deterministic signed offset in `-bound..=bound`.
    pub fn signed(&mut self, bound: i16) -> i16 {
        let span = (i32::from(bound) * 2 + 1) as u64;
        (self.next_u64() % span) as i16 - bound
    }
}

/// Renders `code` with its [`QUIET_ZONE`] into a square grayscale buffer at `scale` px/module.
pub fn render_luma(code: &QrCode, scale: usize) -> (usize, Vec<u8>) {
    render_luma_levels(code, scale, 0, 255)
}

/// Renders `code` with custom `dark` and `light` pixel levels at `scale` pixels per module.
pub fn render_luma_levels(code: &QrCode, scale: usize, dark: u8, light: u8) -> (usize, Vec<u8>) {
    let total = code.size() + 2 * QUIET_ZONE;
    let side = total * scale;
    let mut pixels = vec![light; side * side];
    for my in 0..code.size() {
        for mx in 0..code.size() {
            if !code.is_dark(mx, my) {
                continue;
            }
            let y0 = (my + QUIET_ZONE) * scale;
            let x0 = (mx + QUIET_ZONE) * scale;
            for dy in 0..scale {
                let start = (y0 + dy) * side + x0;
                pixels[start..start + scale].fill(dark);
            }
        }
    }
    (side, pixels)
}

/// Places a square `src` image at `(ox, oy)` inside a `width x height` white canvas.
pub fn embed_in_canvas(
    src_side: usize,
    src: &[u8],
    width: usize,
    height: usize,
    ox: usize,
    oy: usize,
) -> Vec<u8> {
    let mut canvas = vec![255u8; width * height];
    for y in 0..src_side {
        let dst = (oy + y) * width + ox;
        canvas[dst..dst + src_side].copy_from_slice(&src[y * src_side..(y + 1) * src_side]);
    }
    canvas
}

/// Repacks a tight `width x height` buffer into rows of `stride`, optionally omitting the last
/// row's padding bytes.
pub fn repack_with_stride(
    src: &[u8],
    width: usize,
    height: usize,
    stride: usize,
    omit_last_padding: bool,
) -> Vec<u8> {
    let len = if omit_last_padding {
        stride * (height - 1) + width
    } else {
        stride * height
    };
    let mut out = vec![0xAAu8; len];
    for y in 0..height {
        let dst = y * stride;
        out[dst..dst + width].copy_from_slice(&src[y * width..(y + 1) * width]);
    }
    out
}

/// Adds deterministic uniform noise in `-amp..=amp` and flips `flip_pct` percent of pixels.
pub fn add_noise_and_flips(src: &[u8], amp: i16, flip_pct: u64, seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    src.iter()
        .map(|&px| {
            let shifted = (i16::from(px) + rng.signed(amp)).clamp(0, 255) as u8;
            if rng.next_u64() % 100 < flip_pct {
                255 - shifted
            } else {
                shifted
            }
        })
        .collect()
}

/// Applies a linear brightness gradient across columns while keeping contrast intact.
pub fn apply_gradient(src: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut out = vec![0u8; width * height];
    for y in 0..height {
        for x in 0..width {
            let px = i32::from(src[y * width + x]);
            let base = 25 + (x * 110 / width.max(1)) as i32;
            let val = base + (px * 115 / 255);
            out[y * width + x] = val.clamp(0, 255) as u8;
        }
    }
    out
}

/// Applies a 3x3 box blur to a grayscale image.
pub fn box_blur_3x3(src: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut out = vec![0u8; width * height];
    for y in 0..height {
        for x in 0..width {
            let mut sum = 0u32;
            let mut count = 0u32;
            for ny in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                    sum += u32::from(src[ny * width + nx]);
                    count += 1;
                }
            }
            out[y * width + x] = (sum / count) as u8;
        }
    }
    out
}

/// Rotates a square image clockwise by 90 degrees `quarter_turns` times.
pub fn rotate_90(src: &[u8], side: usize, quarter_turns: usize) -> Vec<u8> {
    let mut cur = src.to_vec();
    for _ in 0..(quarter_turns % 4) {
        let mut next = vec![255u8; side * side];
        for y in 0..side {
            for x in 0..side {
                next[x * side + (side - 1 - y)] = cur[y * side + x];
            }
        }
        cur = next;
    }
    cur
}

/// Mirrors an image horizontally.
pub fn mirror_horizontal(src: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut out = vec![255u8; width * height];
    for y in 0..height {
        for x in 0..width {
            out[y * width + (width - 1 - x)] = src[y * width + x];
        }
    }
    out
}

fn sample_bilinear(src: &[u8], w: usize, h: usize, sx: f64, sy: f64) -> u8 {
    let x = sx - 0.5;
    let y = sy - 0.5;
    if x < 0.0 || y < 0.0 || x >= (w - 1) as f64 || y >= (h - 1) as f64 {
        return 255;
    }
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let fx = x - x0 as f64;
    let fy = y - y0 as f64;
    let p00 = f64::from(src[y0 * w + x0]);
    let p10 = f64::from(src[y0 * w + x0 + 1]);
    let p01 = f64::from(src[(y0 + 1) * w + x0]);
    let p11 = f64::from(src[(y0 + 1) * w + x0 + 1]);
    let top = p00 + fx * (p10 - p00);
    let bot = p01 + fx * (p11 - p01);
    (top + fy * (bot - top)).round().clamp(0.0, 255.0) as u8
}

/// Rotates a square image by `degrees` using bilinear sampling into a padded white canvas.
pub fn rotate_bilinear(src: &[u8], side: usize, degrees: f64) -> (usize, Vec<u8>) {
    let rad = degrees.to_radians();
    let (sin, cos) = rad.sin_cos();
    let out_side = ((side as f64) * (cos.abs() + sin.abs())).ceil() as usize + 16;
    let cx_in = side as f64 * 0.5;
    let cx_out = out_side as f64 * 0.5;
    let mut out = vec![255u8; out_side * out_side];
    for y in 0..out_side {
        for x in 0..out_side {
            let dx = x as f64 + 0.5 - cx_out;
            let dy = y as f64 + 0.5 - cx_out;
            let sx = dx * cos + dy * sin + cx_in;
            let sy = -dx * sin + dy * cos + cx_in;
            out[y * out_side + x] = sample_bilinear(src, side, side, sx, sy);
        }
    }
    (out_side, out)
}

/// Applies a mild perspective keystone narrowing the top edge by `strength` (e.g. `0.15`).
pub fn apply_keystone(src: &[u8], side: usize, strength: f64) -> (usize, Vec<u8>) {
    let pad = 24usize;
    let out_side = side + 2 * pad;
    let mut out = vec![255u8; out_side * out_side];
    let s = side as f64;
    for y in 0..out_side {
        for x in 0..out_side {
            let u = (x as f64 + 0.5 - pad as f64) / s;
            let v = (y as f64 + 0.5 - pad as f64) / s;
            // Inverse keystone: top (v=0) is narrower by `strength` and shifted slightly right.
            let denom = 1.0 - strength * (1.0 - v);
            let sv = v / denom;
            let su = 0.5 + (u - 0.5) / denom;
            if (0.0..=1.0).contains(&su) && (0.0..=1.0).contains(&sv) {
                out[y * out_side + x] = sample_bilinear(src, side, side, su * s, sv * s);
            }
        }
    }
    (out_side, out)
}

/// Draws one 7x7 QR finder pattern at `(ox, oy)` in a `width`-wide grayscale buffer.
pub fn draw_finder_decoy(buf: &mut [u8], width: usize, ox: usize, oy: usize, scale: usize) {
    for r in 0..7usize {
        for c in 0..7usize {
            if r.abs_diff(3).max(c.abs_diff(3)) == 2 {
                continue;
            }
            for dy in 0..scale {
                let row = (oy + r * scale + dy) * width + ox + c * scale;
                buf[row..row + scale].fill(0);
            }
        }
    }
}

/// Renders `code` centred in a `side x side` white frame at `module_size` px/module rotated by
/// `degrees` using nearest-module sampling at each pixel centre.
pub fn render_nearest_rotated(
    code: &QrCode,
    module_size: f64,
    degrees: f64,
    side: usize,
) -> Vec<u8> {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let center = side as f64 * 0.5;
    let mod_center = code.size() as f64 * 0.5;
    let mut pixels = vec![255u8; side * side];
    for y in 0..side {
        for x in 0..side {
            let (dx, dy) = (x as f64 + 0.5 - center, y as f64 + 0.5 - center);
            let mx = (dx * cos + dy * sin) / module_size + mod_center;
            let my = (-dx * sin + dy * cos) / module_size + mod_center;
            if mx >= 0.0 && my >= 0.0 {
                let (c, r) = (mx.floor() as usize, my.floor() as usize);
                if c < code.size() && r < code.size() && code.is_dark(c, r) {
                    pixels[y * side + x] = 0;
                }
            }
        }
    }
    pixels
}
