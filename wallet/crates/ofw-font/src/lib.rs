//! This crate reads a TrueType font, draws its glyphs, and lays out text on one line or wrapped.
//!
//! [`Font::parse`] reads a font's tables and checks them up front. The font maps characters to
//! glyphs through cmap formats 4 and 12, kerns pairs through GPOS pair adjustments or the old
//! kern table, and gives each glyph's outline from glyf, simple or composite. [`GlyphCache`]
//! draws each glyph once per face and size into a coverage [`Mask`] using `ofw-raster`, with
//! grayscale anti-aliasing and no hinting. [`layout_line`], [`ellipsize`] and [`wrap`] place text left to
//! right with kerning, one glyph per character.
//!
//! Text from users, files or the network goes through [`display_safe`] before layout, so it
//! shows on one line with nothing hidden or reordered.
//!
//! The wallet bundles one face family, IBM Plex Sans, as [`REGULAR`] and [`SEMIBOLD`].
//! `wallet/assets/fonts/OFL.txt` holds its license.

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

pub use cache::{Glyph, GlyphCache};
pub use layout::{ellipsize, layout_line, wrap, Line, PositionedGlyph};
pub use ofw_raster::{Mask, Path};
pub use parse::{Font, FontError, GlyphId, LineMetrics};
pub use safe::display_safe;

/// This is IBM Plex Sans Regular 1.3.6, the face for body text.
pub static REGULAR: &[u8] = include_bytes!("../../../assets/fonts/IBMPlexSans-Regular.ttf");

/// This is IBM Plex Sans SemiBold 1.3.6, the face for strong text and headings.
pub static SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/IBMPlexSans-SemiBold.ttf");
