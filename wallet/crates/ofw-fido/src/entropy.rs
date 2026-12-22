//! The caller supplies randomness for CTAP separately from the keyring's own draws.

use ofw_keyslot::EntropyError;

const SECRET_DRAW_LEN: usize = 32;
const IV_DRAW_LEN: usize = 16;

/// One draw site in a CTAP exchange.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Draw {
    /// Platform key-agreement scalar for one exchange.
    FidoKeyAgreement,
    /// IV for one encryption under PIN protocol 2.
    FidoIv,
    /// Client data hash for one command.
    FidoClientDataHash,
}

impl Draw {
    /// Every draw site in registry order.
    pub const ALL: [Self; 3] = [
        Self::FidoKeyAgreement,
        Self::FidoIv,
        Self::FidoClientDataHash,
    ];

    /// Domain label that identifies the draw to the caller's entropy source.
    pub const fn label(self) -> &'static str {
        match self {
            Self::FidoKeyAgreement => "openfrost/fido/v1/draw/key-agreement",
            Self::FidoIv => "openfrost/fido/v1/draw/iv",
            Self::FidoClientDataHash => "openfrost/fido/v1/draw/client-data-hash",
        }
    }

    /// Number of random bytes drawn at this site.
    pub const fn byte_len(self) -> usize {
        match self {
            Self::FidoKeyAgreement | Self::FidoClientDataHash => SECRET_DRAW_LEN,
            Self::FidoIv => IV_DRAW_LEN,
        }
    }
}

/// The caller's entropy source for CTAP. A source that also serves keyslots can implement
/// both this trait and [`ofw_keyslot::Entropy`].
pub trait Entropy {
    /// Fills all of `out` with random bytes for `draw`, or fails with [`EntropyError`].
    fn fill(&mut self, draw: Draw, out: &mut [u8]) -> Result<(), EntropyError>;
}

#[cfg(test)]
mod tests {
    use crate::Draw;
    use std::collections::BTreeSet;

    #[test]
    fn draw_labels_and_lengths_match_the_fido_registry() {
        let registry = [
            (
                Draw::FidoKeyAgreement,
                "openfrost/fido/v1/draw/key-agreement",
                32,
            ),
            (Draw::FidoIv, "openfrost/fido/v1/draw/iv", 16),
            (
                Draw::FidoClientDataHash,
                "openfrost/fido/v1/draw/client-data-hash",
                32,
            ),
        ];
        let mut labels = ofw_keyslot::Draw::ALL
            .map(ofw_keyslot::Draw::label)
            .into_iter()
            .collect::<BTreeSet<_>>();
        assert_eq!(Draw::ALL.len(), registry.len());
        for (draw, (expected, label, len)) in Draw::ALL.into_iter().zip(registry) {
            assert_eq!(draw, expected);
            assert_eq!(draw.label(), label);
            assert_eq!(draw.byte_len(), len);
            assert!(labels.insert(label));
        }
    }
}
