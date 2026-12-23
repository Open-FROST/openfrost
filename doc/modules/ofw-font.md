# ofw-font

This page covers the wallet's font crate in `wallet/crates/ofw-font`. The crate reads a TrueType
font, draws its glyphs into coverage masks and lays out text. It also lays out and draws secret
text. It depends on the wallet's `ofw-raster` and `ofw-secret` crates and has no unsafe code.

## Font

The wallet bundles Inter 4.1 in `wallet/assets/fonts/`, as Regular and SemiBold, with its
license in `OFL.txt`. `ofw_font::REGULAR` and `ofw_font::SEMIBOLD` hold the two faces.

- **Why.** The project's maintainer chose a face in the style of SF, Apple's system font, for
  OpenFROST's wallet and planned signers. Apple's license allows SF only as the system font on
  Apple platforms, and it forbids bundling SF. Inter follows SF's style. Its SIL Open Font License
  1.1 lets the MIT-licensed wallet and signers bundle Inter. Native SwiftUI controls on iPhone and
  iPad keep Apple's system font, and the parked laptop signer keeps its own fonts
  ([decision 48](../decisions.md#48-bundle-inter-in-place-of-ibm-plex-sans)).
- **Coverage.** Inter has every character of Latin-1 and Latin Extended-A except the soft hyphen
  (U+00AD) and the deprecated U+0149. [Untrusted text](#untrusted-text-safers) gives the handling
  of those two characters. Inter also has the bitcoin sign (U+20BF), the lozenge (U+25CA) and the
  ellipsis (U+2026). The Frostsnap app uses Noto Sans, so the two apps don't share a face.
- **Source.** The files come unchanged from the `rsms/inter` GitHub release `v4.1`, in
  `Inter-4.1.zip`. The zip's SHA-256 is
  `9883fdd4a49d4fb66bd8177ba6625ef9a64aa45899767dde3d36aa425756b11e`. GitHub publishes no
  digest for that release asset. The two static TrueType faces sit at `extras/ttf/` in the zip.
- **License.** The SIL Open Font License 1.1 covers Inter, with no Reserved Font Name. The face
  files ship unmodified under their upstream names alongside `OFL.txt`, which is Inter's
  `LICENSE.txt` byte for byte. A release ships `OFL.txt` with the app.

| File | SHA-256 |
| --- | --- |
| `Inter-Regular.ttf` | `40d692fce188e4471e2b3cba937be967878f631ad3ebbbdcd587687c7ebe0c82` |
| `Inter-SemiBold.ttf` | `78a843fade9d4612a5567302fb595b56976eb5fcebf4fea5a5912d638bafcde3` |
| `OFL.txt` | `262481e844521b326f5ecd053e59b98c8b2da78c8ee1bdbb6e8174305e54935a` |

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
  bearing `lsb`. The outline moves by the difference, which is zero for every glyph in Inter.
- The parser doesn't read two corners of TrueType.
  - A component with the `USE_MY_METRICS` flag doesn't lend the composite its metrics. The
    composite's own hmtx entry places the composite and gives its advance. Inter Regular sets the
    flag on 1,475 components, and SemiBold sets the flag on 1,472. Nonzero Y offsets appear in
    157 such components in Regular and 156 in SemiBold. The component and composite have different
    left side bearings in 142 cases in Regular and 137 in SemiBold. Horizontal placement and
    advance still agree. Those components have zero X offsets and matching advances. No component
    in Inter scales, and every glyph's left side bearing equals its xMin.
  - The parser doesn't read an anchor on a phantom point, past a glyph's own points, and the
    composite then draws nothing. Inter places no component by its points.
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
- Inter has no `kern` table, and both `kern` features in GPOS name lookups 1, 2 and 3, well within
  the parser's limits. Those three lookups hold five pair subtables, with lookup 1 behind an
  extension. Inter's kern lookups set only the mark filtering flag (`0x0010`), which the parser
  ignores. Each subtable sets value format 1 to `0x0004` and value format 2 to `0`, so
  ignoring the second glyph's value record loses no adjustment.
- The crate draws no contextual alternates. CoreText applies Inter's `calt` feature, which swaps
  glyphs such as `:` and `(` before a capital, and the pair `->`. CoreText draws every other pair
  of printable ASCII characters with the default glyphs, and gives each such pair the same kerning
  as the crate. That covers 927 kerned pairs in Regular and 1,055 in SemiBold. CoreText also gives
  the crate's width for "Rent, December" at 13 px, 98.8774 px in Regular and 100.6992 px in
  SemiBold.

## Glyph masks (`cache.rs`)

- `GlyphCache` draws each glyph once per face and size. Each mask's `left` and `top` place its
  top-left pixel relative to the pen on the baseline.
- `GlyphCache` stores its entries in a `BTreeMap`. Rust's default `HashMap` seeds its hasher from
  operating-system randomness, outside an app's single entropy path. Clippy's
  `disallowed-types` rule in `clippy.toml` bans `HashMap`, `HashSet`, `RandomState` and
  `DefaultHasher` across the crate.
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
- `layout_line` gives each glyph's pen position in pixels and the byte offset of its character. A
  size outside `f32::MIN_POSITIVE..=16384.0` lays out with a scale of zero, so positions and widths
  stay finite.
- When a glyph has zero advance and ink after a base glyph, layout centres the mark's ink over the
  base's advance box. Layout reads the ink bounds from the `glyf` header and `hmtx` bearing,
  without decoding an outline or allocating memory. The mark takes no kerning, leaves the pen in
  place, and becomes the previous glyph. A mark between two letters therefore blocks their pair
  kerning. A zero-advance glyph without ink, or one before any base glyph, stays at the pen. Each
  kept mark centres over its base, so its ink reaches at most a quarter em from the base's middle.
  In font units, each kept mark's ink stays within 1/16 em of the line box and within 1/8 em past
  the edges of `i`. Whole-pixel mask rounding adds at most one pixel per edge. A base narrower than
  `i` gives a larger overhang, up to a quarter em from the base's middle. A kept mark can touch the
  mark on a neighbouring narrow letter, like Inter's own `ï`. Layout places marks horizontally
  only, because the crate has no vertical mark attachment. A mark above a capital can therefore
  touch the top of the capital. Precomposed letters such as É draw their accent above the capital.
- `ellipsize` reads the text only up to the first character that takes the line past the width.
  It measures the exact text that it returns, including the kerning against "…", so the text
  always fits. The text before "…" never ends in a space. It gives an empty string when even "…"
  is too wide, and a width that isn't a number fits nothing.
- `wrap` breaks lines at spaces, and inside a word only when the word is wider than a line. Each
  newline starts a new line, and empty paragraphs produce empty lines. `wrap` splits a word that
  doesn't fit at the first prefix that overflows, and never splits a word before a zero-advance
  glyph. Each fragment keeps at least one character, even when that character exceeds the width.
  `wrap` measures whole words before it splits them, so negative kerning can make a word fit even
  when an earlier prefix is too wide.

## Untrusted text (`safe.rs`)

- `is_label_content` checks one source character for a visible base. It uses the same
  hidden and replacement ranges as `display_safe`. It also excludes whitespace and
  combining marks. A label can still include marks alongside a visible base.
- `display_safe` replaces every control character, every hidden or reordering character, U+0149
  and every private-use character with `◊`. Private-use characters have no agreed meaning, and a
  bundled font can draw them as marks with zero advance.
- `display_safe` also turns marks that advance, cross a base, leave the line box, span two
  characters, or exceed half an em into `◊`. U+0313 and U+0315 draw through the middle of their
  base in Inter. U+0343 is the canonical equivalent of U+0313 and draws into capitals and digits.
  U+0323 has a positive advance in Inter, so it draws beside its base. U+0347 reaches more than
  1/16 em below the line box. The remaining blocked marks are overlays (U+0334 to U+0338), wide
  single marks (U+0356, U+1DCB, U+1DCC, U+1DFF), and double diacritics (U+035C to U+0362, U+1DCD,
  U+1DFC). The combining marks for symbols (U+20D0 to U+20FF) and the half marks (U+FE20 to U+FE2F)
  become `◊` too.
- A non-whitespace character takes at most one mark from the combining ranges, and extra marks
  become `◊`. A blocked mark in those ranges also uses its character's one mark. A mark at the
  start of the text or right after whitespace has no base character and becomes `◊`. The text then
  shows on one line in character order. The tables follow
  [decision 23](../decisions.md#23-the-laptop-window-uses-glow-has-no-clipboard-and-marks-hidden-characters-with-a-lozenge)
  and add the private-use areas, U+0149, the blocked mark classes, U+2DE0 to U+2DFF and U+A69E to
  U+A69F.
- An audit checks every mapped character in both bundled faces whose advance is under 1/16 em. It
  also checks that every mapped combining mark that `display_safe` keeps has zero advance. Inkless
  narrow glyphs become `◊`, and inked marks never lead or stack. Each kept mark draws at most half
  an em wide and stays within 1/16 em of the line box. Its ink never enters the body band from
  0.1 em to 0.4 em above the baseline. The audit lays out each kept mark after the letter i. It
  checks that the mark centres over i and reaches at most 1/8 em past either edge of i's advance
  box.
- Inter lacks two characters of Latin-1 and Latin Extended-A, and `display_safe` shows both as
  `◊`. The soft hyphen (U+00AD) is a hidden character. Unicode deprecates U+0149 in favour of
  U+02BC followed by "n". One `◊` keeps one output character per input character, so the length
  limit still holds. Layout draws a character that the font lacks as `.notdef`, so the wallet's
  own strings must use neither character.
- `display_safe` cuts text longer than `max_chars` characters to `max_chars` characters, and makes
  the last character "…". It reads at most `max_chars + 1` characters, so a huge label costs no
  more than a short label. `display_safe_chars` applies the same replacements one
  character at a time without truncating or copying the text.

## Secret text (`secret.rs`)

Backup words, a typed prefix, the completions of a prefix and dice rolls are secret, and so are
the pixels that show the secrets. An app that shows these secrets draws them through this path,
and the wallet's secure text field will draw through the same path.

- **Isolation.** The path never calls `display_safe`, `ellipsize`, `wrap` or `layout_line`,
  because nothing wipes their strings and vectors. A test scans `src/secret.rs` and the non-test
  files under `src/secret/`, skipping comments, lifetimes and literals. Each scanned file must
  hold ASCII bytes only and no leading `#!`. The scan fails on those four helpers and on the
  string, vector, container, allocating, formatting, printing and panicking names in its
  `UNWIPED` list.
  `Box` and `clone` stay off the list, because `secret.rs` uses `Box<[Glyph]>` for the public
  cache and `font.clone()` for the public font. The scan checks direct names only, so a review
  still has to catch an indirect copy.
- **Alphabet.** The text is ASCII bytes in an `ofw_secret::Secret`. ASCII covers BIP-39 words,
  digits and the symbols of a full keypad. Layout refuses every byte outside printable ASCII,
  from the space (0x20) to the tilde (0x7E). That includes control characters and each byte of a
  character beyond ASCII.
- **Cache.** `SecretGlyphCache::new` draws all 95 glyphs of the alphabet at one size, and then
  never draws again. So the cache holds the same masks whatever secret it shows. It refuses a
  size that isn't above zero and at most 512 px. At 512 px the 95 masks of Inter take 7.4 MB in
  Regular and 8.0 MB in SemiBold. A release build draws one cache in about 14 ms. The masks aren't
  secret, so the cache leaves its masks unwiped.
- **Masks.** A `Mask` from `Mask::from_path` keeps its coverage in a plain `Vec` that nothing
  wipes, so only public shapes may reach a mask. On this path the only source of masks is
  `draw_printable_ascii` in `cache.rs`, which takes a font and a size and no text. So the font
  must be public, and the size must not depend on a secret. The size from the user's font scale
  meets both rules. The cmap, advance and kerning lookups of layout allocate nothing, and the
  only allocation of layout is the run's own `Secret`. Drawing blends cached masks into the
  surface, and builds no mask. The same scan, with the same limit, fails on the mask and outline
  builders in its `MASK_MAKERS` list. They include `draw_glyph`, `from_path`, `Mask`,
  `GlyphCache`, `outline` and `Path`.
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
  keeps the last glyph, base box and pen position in plain locals, which the compiler may hold in
  registers or stack slots. Volatile wipes don't reach those copies.

## Tests

- `tests/parse.rs` reads both bundled faces, pins their 2,937 glyphs and positive `.notdef`
  advance, and checks coverage. It also pins kerning samples from all five pair subtables. It
  draws an O and checks its two contours. It checks that truncated and corrupted fonts never
  panic, including mark layout.
- `tests/common/mod.rs` builds tiny fonts byte by byte. `tests/tables.rs` uses these fonts to test
  cmap formats 4 and 12, the kern table and GPOS. `tests/glyphs.rs` uses them to test composites,
  shifted mark bearings, the TrueType curve rule and the limits on hostile glyphs.
- `tests/layout.rs`, `tests/cache.rs` and `tests/safe.rs` cover layout, mark centring, recorded
  line widths in both faces, the cache and `display_safe`, including a 10,000-character hostile
  label.
- `tests/names.rs` scans `src/secret.rs` and non-test files under `src/secret/` for string,
  vector and mask-building identifiers. It also scans every `.rs` file under `src/` to reject
  OS-seeded hashers, alongside Clippy's `disallowed-types` ban in `clippy.toml`. A shebang line
  could hide a name from the lexer. So a file that starts with `#!` but not `#![` fails that
  scan, even after a byte order mark. Clippy's ban also covers code that `include!` or a
  `#[path]` module brings in from other files.
  `tests/lexer/tests.rs` checks the lexer against names in code, comments, lifetimes and
  literals.
- `tests/secret.rs` draws secret text in both faces into surfaces of both formats and odd strides,
  and checks every pixel against a canvas. It draws each byte of the alphabet alone and checks
  those pixels against a canvas too. It also checks the width, the refusals, the clip and `Debug`.
  A `compile_fail` example on `SecretRun::draw` shows that a run can't draw into a `Canvas`.
  Another `compile_fail` example on `SecretRun` shows that a run has no `Clone`.
- Unit tests in `src/secret/tests.rs` copy each run's bytes before its drop. After the drop, they
  read the `Secret`'s own drop hook, on a plain drop and on a refused layout. Another unit test
  builds caches of Regular and SemiBold at 15 sizes from 1 px to 512 px, destructuring both
  `SecretGlyphCache` and `Glyph`. At each size the cache holds the 95 glyphs of printable ASCII,
  each equal to the plain path's glyph, and nothing else. The cache stays unchanged and calls
  `draw_glyph` zero times across every single byte, every byte pair, words and refused texts.
  Each run, laid out or refused after it allocated, leaves its whole buffer and its stored length
  zero. A second cache built after that drawing equals the first cache.
- `tests/regressions.rs` covers six areas, and each regression failed before its fix.
  - Offset scaling
  - Narrow-advance characters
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
- `tests/inter_metrics.rs` audits both bundled faces against the outline metrics, lookup flags,
  extension index and GPOS assumptions above, with an independent byte reader.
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
