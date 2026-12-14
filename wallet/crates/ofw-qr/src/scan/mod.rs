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
//! 4. Scan every row for 1:1:3:1:1 finder runs and cross-check vertically, horizontally and along
//!    both diagonals. From an H/V span of 14 pixels, a failed diagonal check drops the hit. Below
//!    that span, the hit stays but ranks lower. Retain up to 256 strongest candidates per pass
//!    via a 128-entry active band, inside a per-pass budget that charges cross-checked pixels
//!    and every store entry a lookup, retirement or eviction visits during the row scan.
//! 5. Take the top 48 candidates seen at least twice per pass. Pick up to 48 near-right triples
//!    whose module sizes agree within 50 percent and try at most 24 per pass. Order corners by
//!    cross product.
//! 6. Snap the estimated dimension to `4v + 17`, then locate the bottom-right alignment pattern
//!    within a per-call budget of 2,000,000 pixel reads, with parallelogram fallback. Build an
//!    `f64` homography and pre-check the 30 format modules (plus 36 version modules for versions
//!    7+) in both orientations before sampling a full grid. Enforce a per-call cap of 1,000,000
//!    projected points across both passes. Remove a decoded triple's three finders from the pool
//!    so later attempts skip consumed corners.
//! 7. Decode format and version BCH words, unmask and de-interleave codewords. Correct blocks
//!    with Berlekamp-Massey, Chien and Forney, then parse numeric, alphanumeric and byte segments.
//! 8. Decode each orientation whose header pre-check passed, transposing the grid for mirrored
//!    symbols. Sample module centres on every attempted triple first. Then retry the failed
//!    triples with 5-point majority sampling at module size 1.8 or larger.
//! 9. Return each distinct payload once, capped at [`MAX_CODES_PER_FRAME`].
//!
//! # Limits
//!
//! [`Frame::new`] refuses zero sides, sides above [`MAX_FRAME_SIDE`], strides smaller than the
//! width and buffers shorter than `stride * (height - 1) + width`. The decoder refuses non-finite
//! transforms, out-of-frame samples, mismatched version words and uncorrectable blocks. It also
//! refuses empty payloads, out-of-range digit or alphanumeric groups and ECI, Kanji, structured
//! append or FNC1 modes.

mod align;
mod align_check;
mod binarize;
mod budget;
mod finder;
mod finder_store;
mod frame;
mod grid_decode;
mod parse;
mod perspective;
mod rs_decode;
mod triples;

#[cfg(test)]
use std::cell::Cell;

use crate::qr::tables::symbol_size;
use binarize::BinaryImage;
use budget::ReadBudget;
use grid_decode::HeaderCheck;
use parse::DecodeOutcome;
use perspective::{Perspective, Point};
use triples::FinderTriple;

#[cfg(test)]
#[path = "read_budget_tests.rs"]
mod read_budget_tests;

pub use frame::{Frame, FrameError, MAX_FRAME_SIDE};

/// Maximum number of distinct QR payloads returned from one frame.
pub const MAX_CODES_PER_FRAME: usize = 4;

const MIN_MAJORITY_MODULE_SIZE: f64 = 1.8;
const MAX_DECODE_ATTEMPTS: usize = 24;

#[cfg(test)]
thread_local! {
    static LAST_FULL_GRIDS: Cell<usize> = const { Cell::new(0) };
    static LAST_SAMPLE_POINTS: Cell<usize> = const { Cell::new(0) };
    static LAST_READ_BUDGET_HIT: Cell<bool> = const { Cell::new(false) };
    static LAST_ALIGN_PIXELS: Cell<usize> = const { Cell::new(0) };
    static LAST_ALIGN_READS: Cell<usize> = const { Cell::new(0) };
    static LAST_ALIGN_REFUSED: Cell<bool> = const { Cell::new(false) };
}

#[cfg(test)]
fn record_read_stats(budget: &ReadBudget) {
    let (grids, points, hit) = budget.stats();
    LAST_FULL_GRIDS.with(|c| c.set(grids));
    LAST_SAMPLE_POINTS.with(|c| c.set(points));
    LAST_READ_BUDGET_HIT.with(|c| c.set(hit));
    let (charged, reads, refused) = budget.align_stats();
    LAST_ALIGN_PIXELS.with(|c| c.set(charged));
    LAST_ALIGN_READS.with(|c| c.set(reads));
    LAST_ALIGN_REFUSED.with(|c| c.set(refused));
}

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

fn decode_checked_grid(dim: usize, grid: &[bool], headers: HeaderCheck) -> DecodeOutcome {
    let normal = if headers.normal {
        grid_decode::decode_grid(dim, grid)
    } else {
        DecodeOutcome::Failed
    };
    if matches!(normal, DecodeOutcome::Payload(_)) || !headers.mirrored {
        return normal;
    }
    let mirrored = transpose_grid(dim, grid);
    match grid_decode::decode_grid(dim, &mirrored) {
        DecodeOutcome::Failed => normal,
        outcome => outcome,
    }
}

fn try_decode_mode(
    img: &BinaryImage,
    xf: &Perspective,
    dim: usize,
    version: u8,
    majority: bool,
    budget: &mut ReadBudget,
) -> DecodeOutcome {
    let Some(headers) = grid_decode::check_headers(dim, version, |mx, my| {
        xf.sample_module(img, mx, my, majority, budget)
    }) else {
        return DecodeOutcome::Failed;
    };
    if !headers.any() {
        return DecodeOutcome::Failed;
    }
    match xf.sample_grid(img, dim, majority, budget) {
        Some(grid) => decode_checked_grid(dim, &grid, headers),
        None => DecodeOutcome::Failed,
    }
}

/// Tries each candidate version with the alignment corner when one is found, then with the
/// parallelogram corner, sampling module centres or 5-point majorities.
fn try_triple(
    img: &BinaryImage,
    triple: &FinderTriple,
    majority: bool,
    budget: &mut ReadBudget,
) -> DecodeOutcome {
    for version in triples::candidate_versions(triple) {
        if budget.exhausted() {
            return DecodeOutcome::Failed;
        }
        let dim = symbol_size(version);
        let aligned = align::find_alignment(img, triple, dim, budget);
        for corner in aligned.map(Some).into_iter().chain([None]) {
            let Some(xf) = build_transform(triple, dim, corner) else {
                continue;
            };
            match try_decode_mode(img, &xf, dim, version, majority, budget) {
                DecodeOutcome::Failed => {}
                outcome => return outcome,
            }
        }
    }
    DecodeOutcome::Failed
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

/// Decoded payloads and consumed finders of one scan pass.
struct PassState {
    used: Vec<bool>,
    results: Vec<Vec<u8>>,
}

impl PassState {
    fn done(&self, budget: &ReadBudget) -> bool {
        self.results.len() >= MAX_CODES_PER_FRAME || budget.exhausted()
    }

    fn consumed(&self, triple: &FinderTriple) -> bool {
        any_used(&self.used, triple.indices)
    }

    fn record_outcome(&mut self, triple: &FinderTriple, outcome: DecodeOutcome) {
        match outcome {
            DecodeOutcome::Payload(payload) => {
                mark_used(&mut self.used, triple.indices);
                if !self.results.contains(&payload) {
                    self.results.push(payload);
                }
            }
            DecodeOutcome::Empty => mark_used(&mut self.used, triple.indices),
            DecodeOutcome::Failed => {}
        }
    }
}

fn scan_binary(binary: &BinaryImage, budget: &mut ReadBudget) -> Vec<Vec<u8>> {
    let candidates = finder::find_candidates(binary);
    let (pool_len, triples) = triples::select_triples(&candidates);
    let mut pass = PassState {
        used: vec![false; pool_len],
        results: Vec::new(),
    };
    let mut attempted: Vec<&FinderTriple> = Vec::new();
    for triple in &triples {
        if pass.done(budget) || attempted.len() >= MAX_DECODE_ATTEMPTS {
            break;
        }
        if pass.consumed(triple) {
            continue;
        }
        attempted.push(triple);
        let outcome = try_triple(binary, triple, false, budget);
        pass.record_outcome(triple, outcome);
    }
    retry_with_majority(binary, &attempted, &mut pass, budget);
    pass.results
}

/// Retries the attempted triples that failed, sampling 5-point majorities. Centre sampling runs
/// on every attempt first, so damaged codes can't spend the shared budget on retries before a
/// clean code later in the list gets its turn.
fn retry_with_majority(
    binary: &BinaryImage,
    attempted: &[&FinderTriple],
    pass: &mut PassState,
    budget: &mut ReadBudget,
) {
    for &triple in attempted {
        if pass.done(budget) {
            break;
        }
        if triple.raw_mod < MIN_MAJORITY_MODULE_SIZE || pass.consumed(triple) {
            continue;
        }
        let outcome = try_triple(binary, triple, true, budget);
        pass.record_outcome(triple, outcome);
    }
}

/// Detects and decodes up to [`MAX_CODES_PER_FRAME`] distinct non-empty QR payloads from `frame`.
pub fn read(frame: &Frame<'_>) -> Vec<Vec<u8>> {
    let work = frame::WorkImage::from_frame(frame);
    let binary = binarize::binarize(&work);
    let mut budget = ReadBudget::new();
    let mut results = scan_binary(&binary, &mut budget);
    if results.is_empty() && binary.has_any_dark() && !budget.exhausted() {
        // Retry once after a 3x3 majority despeckle so isolated salt-and-pepper flips at scale >= 2
        // do not break finder runs while scale-1 symbols stay untouched on the primary pass.
        let cleaned = binary.despeckle_3x3();
        results = scan_binary(&cleaned, &mut budget);
    }
    #[cfg(test)]
    record_read_stats(&budget);
    results
}
