# ofw-font

This page covers the wallet's font crate in `wallet/crates/ofw-font`. The crate reads a TrueType
font, draws its glyphs into coverage masks and lays out text. It has no dependencies and no
unsafe code.

## Font

The wallet bundles IBM Plex Sans 1.3.6 in `wallet/assets/fonts/`, as Regular and SemiBold, with
its license in `OFL.txt`. `ofw_font::REGULAR` and `ofw_font::SEMIBOLD` hold the two faces.

- **Why.** Plex Sans covers every character the wallet needs, which are Latin-1, Latin Extended-A,
  the bitcoin sign (U+20BF) and the lozenge (U+25CA). Inter 4.1 was the other candidate, and it
  lacks U+0149 and the soft hyphen (U+00AD). Plex's TrueType files are half the size of Inter's.
  The Frostsnap app uses Noto Sans, so the two apps don't share a face.
- **Source.** The files come unchanged from IBM's GitHub release `@ibm/plex-sans@1.3.6`, in
  `ibm-plex-sans.zip`. The zip's SHA-256 is
  `a52bd405930040a6bfdb5c8aff67f1b7205538999986e2186d8f8895ca6a5de1`, the same digest GitHub
  publishes for the release.
- **License.** The SIL Open Font License 1.1 covers the font, with "Plex" as a Reserved Font Name.
  The files ship unmodified, so they keep their name. A subset or any other change to the files
  needs a new name. A release ships `OFL.txt` with the app.

| File | SHA-256 |
| --- | --- |
| `IBMPlexSans-Regular.ttf` | `b47ebd72b5ce53b60f909033ff84d6fc12358cc147e2981f8c321ad3f36246b6` |
| `IBMPlexSans-SemiBold.ttf` | `c51119b25f4a296da2b66edf3201b9aa1735091ed7efc1fca0313346f3851a4d` |
| `OFL.txt` | `7e6b2818edbd8f6a01ae80641cc8f16a51080d08fb4e532be3a0b6f74adb07da` |

## Parsing (`parse.rs`, `directory.rs`, `bytes.rs`)

- `Font::parse` checks the table directory first, and every table must lie within the data. It
  then checks head (its magic number, 16 to 16384 units per em and the loca format), maxp, hhea,
  hmtx, cmap, and that loca holds an offset for every glyph. A font that fails a check gives a
  `FontError`. A glyph whose loca offsets point outside glyf draws nothing.
- Every later read goes through `Bytes`, which checks its bounds. A broken glyph draws nothing
  and broken kerning leaves the font unkerned, so no read panics.
- `Font<'a>` borrows its bytes, and the bundled faces are `Font<'static>`. The fuzz target parses
  bytes that live for one run only, and a font tied to `'static` couldn't borrow such
  short-lived bytes.
- Each parse takes a new number, which keeps faces apart in the glyph cache.

## Characters (`cmap.rs`)

- A Unicode subtable is one on platform 0, or on platform 3 with encoding 1 or 10. Format 12 wins
  over format 4, because format 12 covers every plane.
- A character the font lacks maps to `GlyphId::NOTDEF`, and so does a glyph id past the font's
  glyph count.

## Outlines (`glyf.rs`, `component.rs`, `outline.rs`)

- A simple glyph holds flags, with repeats, then x and y deltas, short or long. Its contour ends
  must rise. A glyph with no contours may stop after its header.
- A composite glyph moves each component by an offset, or by matching a point of the composite
  so far with a point of the component. It can scale the component by one
  scale, two scales or a 2×2 matrix. The offset is scaled too when the component's flag asks for
  a scaled offset.
- TrueType puts the pen `lsb` units left of a glyph's xMin, where hmtx gives the left side
  bearing `lsb`. The outline moves by the difference, which is zero in IBM Plex Sans.
- Two corners of TrueType aren't read. A component with the `USE_MY_METRICS` flag doesn't lend
  the composite its metrics, so the composite's own hmtx entry places the composite and gives
  its advance. IBM Plex Sans sets the flag on 454 components, each at offset 0 with the same
  metrics as its composite, so no glyph moves. An anchor on a phantom point, past a glyph's own
  points, isn't read either, and the composite then draws nothing. IBM Plex Sans places no
  component by its points.
- Composites nest at most 8 deep, which also stops a glyph that contains itself. One outline
  holds at most 65,536 points and 1,024 components. A glyph past a limit draws nothing.
- `Font::outline` gives a `Path` in font units, with y pointing down from the baseline, as on a
  canvas.

## Kerning (`kern.rs`, `gpos.rs`)

- GPOS is read through the lookups that any `kern` feature names, in lookup-list order. A lookup
  of type 2 counts, and so does an extension (type 9) that wraps type 2. An index past the lookup
  list's count names nothing. In each lookup, the first subtable that covers a pair gives the
  pair's value, and the values of all lookups are summed. Only the first glyph's x advance is
  read.
- The kern table counts when GPOS holds no pair kerning, or can't be read. Its format 0
  subtables count when they are horizontal, and not minimum or cross-stream subtables. Their
  values are summed, and a subtable with the override flag replaces the sum for its pairs. Each
  subtable ends where its length says, except the last, which runs to the end of the table.
- A font may make the parser read at most 256 lookup indices, and keep at most 64 lookups and
  256 subtables.
- CoreText gives the same kerning as the crate for every pair the tests check, and the same width
  for "Rent, December" at 13 px.

## Glyph masks (`cache.rs`)

- `GlyphCache` draws each glyph once per face and size. Each mask's `left` and `top` place its
  top-left pixel relative to the pen on the baseline.
- There's no hinting, and masks start on whole pixels. A stem at 1x can straddle two pixels, so
  1x text looks softer than 2x text.
- A glyph wider or taller than 2048 px draws nothing. So does a glyph whose control polygons run
  further than 4,194,304 px in all, because filling an outline takes time in proportion to how
  far its edges run. A size that isn't a positive finite number draws nothing too.
- The cache empties when it would hold more than 4096 masks, or masks of more than 32 MiB in
  all.
- Signed-area accumulation adds up each pixel's winding and takes the size of the sum. A pixel
  the outline covers whole follows the non-zero rule exactly. At a pixel where an edge meets an
  overlap of two contours, or two contours that wind against each other, the coverage is
  approximate.
- `raster.rs` stands in for `ofw-raster`'s `Path` and `Mask`, with the same interface, until
  `ofw-raster` lands. Then `lib.rs` re-exports `ofw_raster::{Mask, Path}` and the stand-in goes.

## Layout (`layout.rs`)

- Text runs left to right with kerning, one glyph per character. There's no shaping and no
  bidirectional reordering, so scripts that need either show each character separately.
- `layout_line` gives each glyph's pen position in pixels and the byte offset of its character.
- `ellipsize` reads the text only up to the first character that takes the line past the width.
  It measures the exact text it returns, kerning against "…" included, so the text always fits.
  The text before "…" never ends in a space. It gives an empty string when even "…" is too wide,
  and a width that isn't a number fits nothing.
- `wrap` breaks lines at spaces, and inside a word only when the word is wider than a line. Each
  newline starts a new line. A character wider than the whole width still gets a line of its
  own, so wrapping always moves forward.

## Untrusted text (`safe.rs`)

- `display_safe` replaces every control character and every hidden or reordering character with
  `◊`. A character keeps one combining mark from the table of marks, and the rest become `◊`, as
  does a mark at the start of the text. The text then shows on one line, in the order it came.
  The tables match the laptop signer's
  ([decision 23](../decisions.md#23-the-laptop-window-uses-glow-has-no-clipboard-and-marks-hidden-characters-with-a-lozenge)).
  Every combining mark IBM Plex Sans can draw is in the table. A mark outside the table has no
  glyph in the font, so it shows as a box of its own.
- Text longer than `max_chars` characters is cut to `max_chars` characters, the last of them
  "…". `display_safe` reads at most `max_chars + 1` characters, so a huge label costs no more
  than a short label.

## Tests

- `tests/parse.rs` reads the bundled faces, checks their coverage, draws an O and checks its two
  contours, and checks that truncated and corrupted fonts never panic.
- `tests/common/mod.rs` builds tiny fonts byte by byte. `tests/tables.rs` uses them for cmap
  formats 4 and 12, the kern table and GPOS, and `tests/glyphs.rs` for composites, the TrueType
  curve rule and the limits on hostile glyphs.
- `tests/layout.rs`, `tests/cache.rs` and `tests/safe.rs` cover layout, the cache and
  `display_safe`, including a hostile label of 10,000 characters.
- `wallet-tools/fuzz` holds the `font_parse` fuzz target, in a workspace of its own. Run it from
  `wallet-tools/fuzz` with `cargo +nightly fuzz run --fuzz-dir . font_parse`.
