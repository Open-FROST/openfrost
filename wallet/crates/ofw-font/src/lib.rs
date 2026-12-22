//! This crate reads a TrueType font, draws its glyphs, and lays out text on one line or wrapped.
//!
//! [`Font::parse`] reads a font's tables and checks them up front. The font maps characters to
//! glyphs through cmap formats 4 and 12, kerns pairs through GPOS pair adjustments or the old
//! kern table, and gives each glyph's outline from glyf, simple or composite. [`GlyphCache`]
//! draws each glyph once per face and size into a coverage [`Mask`] using `ofw-raster`, with
//! grayscale anti-aliasing and no hinting. [`layout_line`], [`ellipsize`] and [`wrap`] place text
//! left to right with kerning, one glyph per character, and centre zero-advance marks over their
//! base glyphs.
//!
//! Text from users, files or the network goes through [`display_safe`] before layout, so it
//! shows on one line with nothing hidden or reordered.
//!
//! The wallet bundles one face family, Inter, as [`REGULAR`] and [`SEMIBOLD`].
//! `wallet/assets/fonts/OFL.txt` holds its license. Inter lacks glyphs for the soft hyphen
//! (U+00AD) and the deprecated U+0149. [`display_safe`] replaces both characters with `◊`.
//! Layout of the wallet's own text draws a missing character as `.notdef`, so the wallet's own
//! strings must use neither character.
//!
//! # Secret text
//!
//! Backup words, a typed prefix, the completions of a prefix and dice rolls take a separate path.
//! That path never calls [`display_safe`], [`ellipsize`], [`wrap`] or [`layout_line`], because
//! nothing wipes their strings and vectors.
//!
//! - [`SecretGlyphCache::new`] draws every glyph of printable ASCII once, at one size of at most
//!   [`MAX_SECRET_PX`]. The cache never draws another glyph, so its contents don't depend on a
//!   secret.
//! - [`SecretGlyphCache::layout`] reads the text from an `ofw_secret::Secret`, as ASCII bytes. It
//!   refuses a byte outside printable ASCII, and text over [`MAX_SECRET_BYTES`] bytes. ASCII
//!   covers BIP-39 words, digits and a keypad's symbols.
//! - A [`SecretRun`] keeps its glyphs in a `Secret` and wipes them when dropped, a refused layout
//!   included. It has no `Clone`, and its `Debug` shows `SecretRun(..)` only.
//! - [`SecretRun::draw`] draws only into an `ofw_raster::Surface`, such as one over a locked
//!   Android bitmap, and allocates nothing. The pixels are secret too, and the caller wipes the
//!   surface after use. A `Canvas` frees its pixels without a wipe, so a run can't draw into a
//!   canvas. Each glyph lands on the whole pixel nearest its pen position. Tests check that a run
//!   matches [`layout_line`] and [`GlyphCache`] masks drawn with [`ofw_raster::draw_mask`] at the
//!   same rounded position.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod bytes;
mod cache;
mod cmap;
mod component;
mod directory;
mod glyf;
mod gpos;
mod kern;
mod layout;
mod outline;
mod parse;
mod safe;
mod secret;

pub use cache::{Glyph, GlyphCache};
pub use layout::{ellipsize, layout_line, wrap, Line, PositionedGlyph};
pub use ofw_raster::{Mask, Path};
pub use parse::{Font, FontError, GlyphId, LineMetrics};
pub use safe::{display_safe, display_safe_chars, is_label_content};
pub use secret::{SecretGlyphCache, SecretRun, SecretTextError, MAX_SECRET_BYTES, MAX_SECRET_PX};

/// This is Inter Regular 4.1, the face for body text.
pub static REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");

/// This is Inter SemiBold 4.1, the face for strong text and headings.
pub static SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");
