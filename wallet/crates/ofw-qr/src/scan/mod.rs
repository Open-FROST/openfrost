//! This module reads QR Code Model 2 symbols from 8-bit grayscale camera frames.
//!
//! # Stages
//!
//! 1. Validate the borrowed [`Frame`] dimensions, row stride and buffer size with checked
//!    arithmetic.
//! 2. Box-average frames larger than 1,920 pixels a side or 1,920 by 1,080 pixels total down to a
//!    bounded working image.
//! 3. Binarize with an adaptive local-mean threshold computed from an integer integral image over
//!    a clamped window around an eighth of the shorter side.
//! 4. Scan every row for 1:1:3:1:1 finder runs and cross-check vertically and horizontally. Add
//!    both diagonal checks once the H/V span reaches 14 pixels. Retain up to 256 strongest
//!    candidates inside a pixel budget via an x-bucketed active band.
//! 5. Take the top 48 candidates seen at least twice. Pick up to 48 near-right triples whose
//!    module sizes agree within 50 percent, then order corners by cross product.
//! 6. Snap the estimated dimension to `4v + 17`, then locate the bottom-right alignment pattern
//!    with parallelogram fallback. Build an `f64` homography and sample module centres. Remove a
//!    decoded triple's three finders from the pool so later attempts skip consumed corners.
//! 7. Decode format and version BCH words, unmask and de-interleave codewords. Correct blocks
//!    with Berlekamp-Massey, Chien and Forney, then parse numeric, alphanumeric and byte segments.
//! 8. Transpose the sampled grid and retry once on failure so mirrored symbols still decode.
//! 9. Return each distinct payload once, capped at [`MAX_CODES_PER_FRAME`].
//!
//! # Limits
//!
//! [`Frame::new`] refuses zero sides, sides above [`MAX_FRAME_SIDE`], strides smaller than the
//! width and buffers shorter than `stride * (height - 1) + width`. The decoder refuses non-finite
//! transforms, out-of-frame samples, mismatched version words and uncorrectable blocks. It also
//! refuses out-of-range digit or alphanumeric groups and ECI, Kanji, structured append or FNC1
//! modes.

mod align;
mod binarize;
mod finder;
mod finder_store;
mod frame;
mod grid_decode;
mod parse;
mod perspective;
mod rs_decode;
mod triples;

use crate::qr::tables::symbol_size;
use binarize::BinaryImage;
use perspective::{Perspective, Point};
use triples::FinderTriple;

pub use frame::{Frame, FrameError, MAX_FRAME_SIDE};

/// Maximum number of distinct QR payloads returned from one frame.
pub const MAX_CODES_PER_FRAME: usize = 4;

const MIN_MAJORITY_MODULE_SIZE: f64 = 1.8;
const MAX_DECODE_ATTEMPTS: usize = 24;

fn transpose_grid(dim: usize, grid: &[bool]) -> Vec<bool> {
    let mut out = vec![false; grid.len()];
    for y in 0..dim {
        for x in 0..dim {
            if let (Some(&val), Some(slot)) = (grid.get(y * dim + x), out.get_mut(x * dim + y)) {
                *slot = val;
            }
        }
    }
    out
}

fn decode_with_mirror(dim: usize, grid: &[bool]) -> Option<Vec<u8>> {
    if let Some(payload) = grid_decode::decode_grid(dim, grid) {
        return Some(payload);
    }
    let mirrored = transpose_grid(dim, grid);
    grid_decode::decode_grid(dim, &mirrored)
}

fn build_transform(triple: &FinderTriple, dim: usize, align: Option<Point>) -> Option<Perspective> {
    let far = dim as f64 - 3.5;
    let src_tl = Point::new(3.5, 3.5);
    let src_tr = Point::new(far, 3.5);
    let src_bl = Point::new(3.5, far);
    let (src_br, dst_br) = if let Some(pt) = align {
        let a = dim as f64 - 6.5;
        (Point::new(a, a), pt)
    } else {
        let br = Point::new(
            triple.tr.x + triple.bl.x - triple.tl.x,
            triple.tr.y + triple.bl.y - triple.tl.y,
        );
        (Point::new(far, far), br)
    };
    Perspective::quad_to_quad(
        [src_tl, src_tr, src_br, src_bl],
        [triple.tl, triple.tr, dst_br, triple.bl],
    )
}

fn try_decode_transform(
    img: &BinaryImage,
    xf: &Perspective,
    dim: usize,
    raw_mod: f64,
) -> Option<Vec<u8>> {
    let grid = xf.sample_grid(img, dim)?;
    if let Some(payload) = decode_with_mirror(dim, &grid) {
        return Some(payload);
    }
    if raw_mod >= MIN_MAJORITY_MODULE_SIZE {
        let voted = xf.sample_grid_majority(img, dim)?;
        return decode_with_mirror(dim, &voted);
    }
    None
}

fn try_triple(img: &BinaryImage, triple: &FinderTriple) -> Option<Vec<u8>> {
    for version in triples::candidate_versions(triple) {
        let dim = symbol_size(version);
        if let Some(aligned) = align::find_alignment(img, triple, dim) {
            if let Some(xf) = build_transform(triple, dim, Some(aligned)) {
                if let Some(payload) = try_decode_transform(img, &xf, dim, triple.raw_mod) {
                    return Some(payload);
                }
            }
        }
        if let Some(xf) = build_transform(triple, dim, None) {
            if let Some(payload) = try_decode_transform(img, &xf, dim, triple.raw_mod) {
                return Some(payload);
            }
        }
    }
    None
}

fn any_used(used: &[bool], indices: [usize; 3]) -> bool {
    indices
        .iter()
        .any(|&i| used.get(i).copied().unwrap_or(false))
}

fn mark_used(used: &mut [bool], indices: [usize; 3]) {
    for idx in indices {
        if let Some(slot) = used.get_mut(idx) {
            *slot = true;
        }
    }
}

fn scan_binary(binary: &BinaryImage) -> Vec<Vec<u8>> {
    let candidates = finder::find_candidates(binary);
    let (pool_len, triples) = triples::select_triples(&candidates);
    let mut used = vec![false; pool_len];
    let mut results: Vec<Vec<u8>> = Vec::new();
    let mut attempts = 0usize;
    for triple in &triples {
        if results.len() >= MAX_CODES_PER_FRAME || attempts >= MAX_DECODE_ATTEMPTS {
            break;
        }
        if any_used(&used, triple.indices) {
            continue;
        }
        attempts += 1;
        if let Some(payload) = try_triple(binary, triple) {
            mark_used(&mut used, triple.indices);
            if !results.contains(&payload) {
                results.push(payload);
            }
        }
    }
    results
}

/// Detects and decodes up to [`MAX_CODES_PER_FRAME`] distinct QR payloads from `frame`.
pub fn read(frame: &Frame<'_>) -> Vec<Vec<u8>> {
    let work = frame::WorkImage::from_frame(frame);
    let binary = binarize::binarize(&work);
    let results = scan_binary(&binary);
    if !results.is_empty() || !binary.has_any_dark() {
        return results;
    }
    // Retry once after a 3x3 majority despeckle so isolated salt-and-pepper flips at scale >= 2
    // do not break finder runs while scale-1 symbols stay untouched on the primary pass.
    let cleaned = binary.despeckle_3x3();
    scan_binary(&cleaned)
}
