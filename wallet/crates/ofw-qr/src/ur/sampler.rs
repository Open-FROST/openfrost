//! Walker-Vose alias sampler matching Blockchain Commons' bc-ur `RandomSampler`.

use super::xoshiro256::Xoshiro256;

/// Alias table for discrete weighted sampling in O(1) per draw.
pub(super) struct RandomSampler {
    probs: Vec<f64>,
    aliases: Vec<usize>,
}

impl RandomSampler {
    /// Builds an alias table from non-negative relative weights in exact bc-ur operation order.
    pub(super) fn new(weights: &[f64]) -> Self {
        let n = weights.len();
        let sum: f64 = weights.iter().copied().sum();
        if n == 0 || sum <= 0.0 {
            return Self {
                probs: Vec::new(),
                aliases: Vec::new(),
            };
        }
        let mut scaled: Vec<f64> = weights.iter().map(|&d| d * (n as f64) / sum).collect();
        let (mut small, mut large) = partition_indices(&scaled);
        let (probs, aliases) = build_alias_tables(&mut scaled, &mut small, &mut large);
        Self { probs, aliases }
    }

    /// Builds the harmonic degree sampler `(1/1, 1/2, ..., 1/seq_len)` for BCR-2024-001.
    pub(super) fn for_degree(seq_len: usize) -> Self {
        let weights: Vec<f64> = (1..=seq_len).map(|i| 1.0 / (i as f64)).collect();
        Self::new(&weights)
    }

    /// Draws one weighted index using two `next_double` calls from `rng`.
    pub(super) fn next(&self, rng: &mut Xoshiro256) -> usize {
        let r1 = rng.next_double();
        let r2 = rng.next_double();
        self.select(r1, r2)
    }

    pub(super) fn select(&self, r1: f64, r2: f64) -> usize {
        if self.probs.is_empty() {
            return 0;
        }
        let last = self.probs.len() - 1;
        // `next_double` can round up to 1.0 about once in 2^54 draws, which would index
        // `probs[n]`. Clamp to the last element so indexing always stays in bounds.
        let index = (((self.probs.len() as f64) * r1) as usize).min(last);
        if r2 < self.probs[index] {
            index
        } else {
            self.aliases[index]
        }
    }
}

fn partition_indices(scaled: &[f64]) -> (Vec<usize>, Vec<usize>) {
    let n = scaled.len();
    let mut small = Vec::with_capacity(n);
    let mut large = Vec::with_capacity(n);
    // Reverse order matches bc-ur's descending index scan from n - 1 down to 0.
    for i in (0..n).rev() {
        if scaled[i] < 1.0 {
            small.push(i);
        } else {
            large.push(i);
        }
    }
    (small, large)
}

fn build_alias_tables(
    scaled: &mut [f64],
    small: &mut Vec<usize>,
    large: &mut Vec<usize>,
) -> (Vec<f64>, Vec<usize>) {
    let n = scaled.len();
    let mut probs = vec![0.0; n];
    let mut aliases = vec![0usize; n];
    while !small.is_empty() && !large.is_empty() {
        let (Some(a), Some(g)) = (small.pop(), large.pop()) else {
            break;
        };
        probs[a] = scaled[a];
        aliases[a] = g;
        scaled[g] += scaled[a] - 1.0;
        if scaled[g] < 1.0 {
            small.push(g);
        } else {
            large.push(g);
        }
    }
    while let Some(g) = large.pop() {
        probs[g] = 1.0;
    }
    while let Some(a) = small.pop() {
        probs[a] = 1.0;
    }
    (probs, aliases)
}
