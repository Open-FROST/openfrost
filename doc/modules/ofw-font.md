# ofw-font

This page covers the wallet's font crate in `wallet/crates/ofw-font`. The crate reads a TrueType
font, draws its glyphs into coverage masks and lays out text. It also lays out and draws secret
text. It depends on the wallet's `ofw-raster` and `ofw-secret` crates and has no unsafe code.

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

- `Font::parse` first checks the table directory, and every table must lie within the data. It
  then checks six tables.
  - head, for its magic number, 16 to 16384 units per em and the loca format
  - maxp, hhea, hmtx and cmap
  - loca, which must hold an offset for every glyph
- A font that fails a check gives a `FontError`. A glyph whose loca offsets point outside glyf
  draws nothing.
- Every later read goes through `Bytes`, which checks its bounds. A broken glyph draws nothing
  and broken kerning leaves the font unkerned, so no read panics.
- `Font<'a>` borrows its bytes, and the bundled faces are `Font<'static>`. The fuzz target parses
  bytes that live for one run only, and a font tied to `'static` couldn't borrow such
  short-lived bytes.
- Each parse takes a new number, which keeps faces apart in the glyph cache.

## Characters (`cmap.rs`)

- The parser treats a subtable as Unicode when the subtable is on platform 0, or on platform 3
  with encoding 1 or 10. The parser prefers format 12 to format 4, because format 12 covers
  every plane.
- A character that the font lacks maps to `GlyphId::NOTDEF`. A glyph id past the font's glyph
  count maps to `GlyphId::NOTDEF` too.

## Outlines (`glyf.rs`, `component.rs`, `outline.rs`)

- A simple glyph holds flags, with repeats, then x and y deltas, short or long. Its contour ends
  must rise, and repeated flags must not exceed its point count. A glyph with no contours may
  stop after its header.
- A composite glyph moves each component by an offset, or by matching a point of the composite
  so far with a point of the component. It can scale the component by one
  scale, two scales or a 2×2 matrix. Scaled offsets use the lengths of the matrix rows,
  as in FreeType, without rotating or shearing the offset vector. Missing or conflicting
  offset flags leave the offset unscaled, as OpenType recommends.
- TrueType puts the pen `lsb` units left of a glyph's xMin, where hmtx gives the left side
  bearing `lsb`. The outline moves by the difference, which is zero in IBM Plex Sans.
- The parser doesn't read two corners of TrueType.
  - A component with the `USE_MY_METRICS` flag doesn't lend the composite its metrics. The
    composite's own hmtx entry places the composite and gives its advance. IBM Plex Sans Regular
    sets the flag on 454 components, and SemiBold sets the flag on 455. Each face has three such
    components with nonzero Y offsets. The component and composite have different left side
    bearings in 32 cases in Regular and 28 in SemiBold. Horizontal placement and advance still
    agree, because the X offsets are zero, the advances match, and each glyph's left side bearing
    equals its xMin.
  - The parser doesn't read an anchor on a phantom point, past a glyph's own points, and the
    composite then draws nothing. IBM Plex Sans places no component by its points.
- Composites nest at most 8 deep, which also stops a glyph that contains itself. One outline
  holds at most 65,536 points and 1,024 components. A glyph past a limit draws nothing.
- `Font::outline` gives a `Path` in font units, with y pointing down from the baseline, as on a
  canvas.

## Kerning (`kern.rs`, `gpos.rs`)

- The parser reads GPOS through the lookups that any `kern` feature names, in lookup-list order.
  A lookup of type 2 counts, and an extension (type 9) that wraps type 2 counts too. An index
  past the lookup list's count names nothing. In each lookup, the first subtable that covers a
  pair gives the pair's value. The parser sums the values of all lookups and reads only the
  first glyph's x advance.
- The parser uses the kern table when GPOS holds no pair kerning, or when the parser can't read
  GPOS. Its format 0 subtables count when they are horizontal, and not minimum or cross-stream
  subtables. The parser sums their values, and a subtable with the override flag replaces the sum
  for its pairs. Each subtable ends where its length says, except the last, which runs to the end
  of the table.
- The parser reads at most 256 lookup indices from a font, and retains at most 64 lookups and 256
  subtables. Only subtables of retained GPOS lookups count toward that budget. At the budget, the
  parser stops reading and keeps the subtables that it already retained, including those from
  the current lookup.
- CoreText gives the same kerning as the crate for every pair the tests check, and the same width
  for "Rent, December" at 13 px.

## Glyph masks (`cache.rs`)

- `GlyphCache` draws each glyph once per face and size. Each mask's `left` and `top` place its
  top-left pixel relative to the pen on the baseline.
- The crate does no hinting, and masks start on whole pixels. A stem at 1x can straddle two
  pixels, so 1x text looks softer than 2x text.
- A glyph wider or taller than 2048 px draws nothing. The time to fill an outline grows in
  proportion to how far its edges run. A glyph whose control polygons run further than
  4,194,304 px in all therefore draws nothing. A size that isn't a positive finite number draws
  nothing too.
- The cache empties when it would hold more than 4096 masks, or masks of more than 32 MiB in
  all.
- Signed-area accumulation sums each pixel's winding and takes the size of the sum. A pixel that
  the outline covers whole follows the non-zero rule exactly. The coverage is approximate at a
  pixel where an edge meets an overlap of two contours, or two contours that wind against each
  other.
- `ofw-raster` draws the masks, and `lib.rs` re-exports `ofw_raster::{Mask, Path}`. The font's
  2048 px side cap fits within the raster limits of 16384 px per side and 2^26 pixels in all.
  A mask that the raster limits reject draws an empty glyph.

## Layout (`layout.rs`)

- Text runs left to right with kerning, one glyph per character. The crate does no shaping and no
  bidirectional reordering, so scripts that need either show each character separately.
- `layout_line` gives each glyph's pen position in pixels and the byte offset of its character.
- `ellipsize` reads the text only up to the first character that takes the line past the width.
  It measures the exact text that it returns, including the kerning against "…", so the text
  always fits. The text before "…" never ends in a space. It gives an empty string when even "…"
  is too wide, and a width that isn't a number fits nothing.
- `wrap` breaks lines at spaces, and inside a word only when the word is wider than a line. Each
  newline starts a new line, and empty paragraphs produce empty lines. `wrap` splits a word that
  doesn't fit at the first prefix that overflows. Each fragment keeps at least one character,
  even when that character exceeds the width. `wrap` measures whole words before it splits them,
  so negative kerning can make a word fit even when an earlier prefix is too wide.

## Untrusted text (`safe.rs`)

- `display_safe` replaces every control character and every hidden or reordering character with
  `◊`. A character keeps one combining mark from the table of marks, and its other marks become
  `◊`. A mark at the start of the text becomes `◊` too. The text then shows on one line, in the
  order it came. The tables follow the laptop signer's tables
  ([decision 23](../decisions.md#23-the-laptop-window-uses-glow-has-no-clipboard-and-marks-hidden-characters-with-a-lozenge))
  and add U+F6D7 and U+F6D8 for the bundled font's private stacked Vietnamese accents. These two
  marks have zero advance and obey the same limit as the listed Unicode combining marks.
- `display_safe` cuts text longer than `max_chars` characters to `max_chars` characters, and makes
  the last character "…". It reads at most `max_chars + 1` characters, so a huge label costs no
  more than a short label.

## Secret text (`secret.rs`)

Backup words, a typed prefix, the completions of a prefix and dice rolls are secret, and so are
the pixels that show the secrets. An app that shows these secrets draws them through this path,
and the wallet's secure text field will draw through the same path.

- **Isolation.** The path never calls `display_safe`, `ellipsize`, `wrap` or `layout_line`,
  because their strings and vectors aren't wiped. A test scans all of `secret.rs`, skipping
  comments, lifetimes and literals. Another test requires ASCII bytes only in `secret.rs` and
  rejects any leading `#!` prefix. The name scan refuses those four helpers, `String`, `format`,
  `format_args`, `write`, `writeln`, `to_string`, `to_string_lossy`, `to_owned`, `to_vec`, `Vec`,
  `vec` and `collect`. It also refuses `to_ascii_lowercase`, `to_ascii_uppercase`, `to_lowercase`,
  `to_uppercase`, `repeat`, `concat`, `join`, `into_vec`, `into_boxed_slice` and `into_boxed_str`.
  It refuses `Rc`, `Arc`, `Cow`, `HashMap`, `HashSet`, `BTreeMap`, `BTreeSet` and `VecDeque`. It
  refuses `println`, `eprintln`, `print`, `eprint`, `dbg`, `panic`, `assert`, `assert_eq`,
  `assert_ne`, `debug_assert`, `debug_assert_eq`, `debug_assert_ne`, `todo`, `unimplemented` and
  `unreachable`. `Box` and `clone` stay off the list because `secret.rs` uses `Box<[Glyph]>` for
  the public cache and `font.clone()` for the public font. The scan checks direct names only, so a
  review still has to catch an indirect copy.
- **Alphabet.** The text is ASCII bytes in an `ofw_secret::Secret`. ASCII covers BIP-39 words,
  digits and the symbols of a full keypad. Layout refuses every byte outside printable ASCII,
  from the space (0x20) to the tilde (0x7E). That includes control characters and each byte of a
  character beyond ASCII.
- **Cache.** `SecretGlyphCache::new` draws all 95 glyphs of the alphabet at one size, and then
  never draws again. So the cache holds the same masks whatever secret it shows. It refuses a
  size that isn't above zero and at most 512 px. At 512 px the 95 masks of IBM Plex Sans take
  6.8 MB for Regular and 7.5 MB for SemiBold. The masks aren't secret, so the cache leaves its
  masks unwiped.
- **Masks.** A `Mask` from `Mask::from_path` keeps its coverage in a plain `Vec` that nothing
  wipes, so only public shapes may reach a mask. On this path the only source of masks is
  `draw_printable_ascii` in `cache.rs`, which takes a font and a size and no text. So the font
  must be public, and the size must not depend on a secret. The size from the user's font scale
  meets both rules. The cmap, advance and kerning lookups of layout allocate nothing, and the
  only allocation of layout is the run's own `Secret`. Drawing blends cached masks into the
  surface, and builds no mask. A test scans all of `secret.rs` and refuses `draw_glyph`,
  `from_path`, `into_mask`, `fill_path`, `Mask`, `Coverage` and `GlyphCache`. It also refuses
  per-glyph outline builders and types (`outline`, `decode`, `to_path`, `Outline` and `Path`). The
  scan checks direct names only, so a review still has to catch an indirect copy.
- **Run.** `SecretGlyphCache::layout` places each byte with the same pen as `layout_line`, so the
  positions and the width agree to the bit. A `SecretRun` allocates its `Secret` before placing
  the first glyph. That buffer stores each glyph's alphabet index and pen position, followed by
  the line's width. Dropping the run wipes those bytes. A refused text drops its run at the
  refusal, wiping every glyph placed before the bad byte. A run accepts at most 1,024 input bytes,
  which takes up to `1024 × 5 + 4` bytes in its `Secret`.
- **Drawing.** `SecretRun::draw` draws only into an `ofw_raster::Surface`, such as one over a
  locked Android bitmap. The pixels are secret too, and the surface's owner wipes them after
  use. A `Canvas` keeps its pixels in a plain buffer that callers can clone and drop without a
  wipe. The type of `draw` therefore excludes a canvas. Each glyph lands on the whole pixel
  nearest its pen position, and drawing allocates nothing. A start position that isn't finite
  draws nothing.
- **Redaction.** `SecretRun` has no `Clone`, and its `Debug` prints `SecretRun(..)`.
  `SecretTextError` names the rule that failed and holds no part of the text.
- **Limits.** Layout reads cmap and kerning tables at offsets that depend on the text. The pen
  keeps the last glyph and its position on the stack. Volatile wipes don't reach copies in
  registers or stack frames.

## Tests

- `tests/parse.rs` reads the bundled faces and checks their coverage. It draws an O and checks
  its two contours. It checks that truncated and corrupted fonts never panic.
- `tests/common/mod.rs` builds tiny fonts byte by byte. `tests/tables.rs` uses these fonts to test
  cmap formats 4 and 12, the kern table and GPOS. `tests/glyphs.rs` uses them to test composites,
  the TrueType curve rule and the limits on hostile glyphs.
- `tests/layout.rs`, `tests/cache.rs` and `tests/safe.rs` cover layout, the cache and
  `display_safe`, including a hostile label of 10,000 characters.
- `tests/secret.rs` draws secret text into surfaces of both pixel formats with odd strides. It
  checks every pixel against plain text on a canvas. It draws each byte of the alphabet alone and
  checks those pixels against a canvas too. It also checks the width, the refusals, the clip,
  `Debug` and the names in `secret.rs`. A `compile_fail` example on `SecretRun::draw` shows that a
  run can't draw into a `Canvas`. Another `compile_fail` example on `SecretRun` shows that a run
  has no `Clone`.
- Unit tests in `src/secret/tests.rs` copy each run's bytes before its drop. After the drop, they
  read the `Secret`'s own drop hook, on a plain drop and on a refused layout. They also check that
  drawing two different secrets leaves the cache unchanged.
- `tests/regressions.rs` covers six areas, and each regression failed before its fix.
  - Offset scaling
  - Private marks
  - Complete horizontal metrics
  - Retained GPOS lookups
  - Flag repeat bounds
  - Words narrowed by kerning
- The glyph fixtures have their own independent flag count check.
- `tests/spec_rules.rs` covers four rules. With each rule disabled on its own, the rule's test
  failed. The wrapped kern length is a compatibility policy and not an OpenType requirement.
  - Wrapped kern lengths
  - Coverage flags
  - cmap array deltas
  - Contours that start off the curve
- `tests/plex_metrics.rs` audits both bundled faces against the metrics assumptions above.
- The table rules follow OpenType's [glyf](https://learn.microsoft.com/en-us/typography/opentype/spec/glyf),
  [hmtx](https://learn.microsoft.com/en-us/typography/opentype/spec/hmtx),
  [cmap](https://learn.microsoft.com/en-us/typography/opentype/spec/cmap),
  [kern](https://learn.microsoft.com/en-us/typography/opentype/spec/kern) and
  [GPOS](https://learn.microsoft.com/en-us/typography/opentype/spec/gpos) definitions.
  The project checked offset scaling and the rejection of overflowing flag repeats against
  [FreeType's glyph loader](https://github.com/freetype/freetype/blob/VER-2-14-2/src/truetype/ttgload.c)
  and against FreeType 2.14.2 at runtime.
- `wallet-tools/fuzz` holds the `font_parse` fuzz target, in a workspace of its own. Run it from
  `wallet-tools/fuzz` with `cargo +nightly fuzz run --fuzz-dir . font_parse`.
