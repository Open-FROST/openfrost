# ofw-qr

This page covers the shared QR and UR crate in `wallet/crates/ofw-qr`. The crate encodes and
decodes uniform resources with fountain parts, encodes QR Code Model 2 symbols and reads QR codes
from grayscale camera frames. OpenFROST Wallet and the planned phone signers share this crate by
path from the wallet workspace. The fountain part chooser and message fingerprints use RustCrypto's
`sha2` (`0.10.9`, default features off) for hashing
([decision 27](../decisions.md#27-never-our-own-crypto)). The reader uses `zeroize` (`1.9.2`)
to wipe its frame buffers. The crate forbids unsafe code, denies panics in non-test builds
and bans OS-seeded hash maps through
`clippy.toml`.

## UR codes (`src/ur/`)

The `ur` module implements uniform resources (BCR-2020-005), minimal Bytewords (BCR-2020-012) and
fountain-coded multipart streams (BCR-2024-001).

- **Types.** `UrType` supports three wire names. `ur:frost-envelope` carries an OpenFROST offline
  envelope. `ur:psbt` carries a Bitcoin PSBT under the current name in BCR-2020-006.
  `ur:crypto-psbt` carries a Bitcoin PSBT under the older name, which BCR-2020-006 deprecates and
  readers still accept.
- **Framing (`cbor.rs`, `bytewords.rs`, `crc32.rs`).** Each UR wraps raw payload bytes inside one
  canonical CBOR byte string. Minimal Bytewords map each byte of that CBOR and its trailing 4-byte
  big-endian CRC-32/ISO-HDLC (`0xedb8_8320`) to two ASCII letters. `UrEncoder` writes uppercase
  ASCII so QR codes use alphanumeric mode, and `UrDecoder` accepts any ASCII letter case.
- **Encoding (`encoder.rs`, `fountain_encoder.rs`).** `UrEncoder::new` refuses empty payloads
  (`Empty`), payloads over `MAX_PAYLOAD_LEN` (`TooLarge`), fragment caps below `MIN_FRAGMENT_LEN`
  (`FragmentTooShort`), fragment caps above `MAX_FRAGMENT_LEN` (`FragmentTooLong`) and splits over
  `MAX_FRAGMENTS` (`TooManyFragments`). When the CBOR message resolves to one fragment, `UrEncoder`
  builds a static single-part UR and `next_part` repeats that string. Longer messages split into
  equal-length fragments with zero padding on the final fragment. Matching `bc-ur`, the nominal
  fragment algorithm can round a fragment above `max_fragment_len` when `max_fragment_len` sits
  near `MIN_FRAGMENT_LEN`. Each multipart UR wraps a canonical 5-element CBOR array
  `[seqNum, seqLen, messageLen, checksum, data]`.
- **Sequence restart (`encoder.rs`).** `UrEncoder::next_part` starts `seqNum` at 1 and restarts at
  1 after 65,535 (`u16::MAX`), because some readers store `seqNum` in a `u16`. Pure parts repeat
  after the restart, and decoders accept repeated parts cleanly.
- **Part chooser (`xoshiro256.rs`, `sampler.rs`, `chooser.rs`, `bitset.rs`).** Sequence numbers 1
  through `seqLen` emit pure single-fragment parts. Later sequence numbers hash the 8 big-endian
  bytes of `(seqNum, checksum)` with SHA-256 to seed `Xoshiro256**` as four big-endian `u64` words.
  A Walker-Vose alias sampler with harmonic weights `1/1` through `1/seqLen` picks the degree. A
  Fisher-Yates prefix then picks fragment indices into a 1,024-bit `FragmentSet`. Both
  `Xoshiro256::next_int` and `RandomSampler::select` clamp the `2^-54` float edge case where
  division rounds to `1.0`. This SHA-256 seed belongs to the wire format and is no source of
  randomness.
- **Decoder checks (`decoder.rs`, `part.rs`, `parse.rs`).** `UrDecoder::receive` checks each part in strict
  order before heavier work runs.
  1. It refuses inputs longer than `MAX_PART_LEN` (4,296 bytes) with `UrError::TooLong`.
  2. It refuses non-ASCII bytes or inputs lacking a case-insensitive `ur:` prefix with
     `UrError::NotUr`.
  3. It lower-cases into one stack buffer of `MAX_PART_LEN` bytes and requires two or three
     non-empty `/`-separated components (`UrError::Malformed`).
  4. It requires type characters in `[a-z0-9-]` (`UrError::Malformed`), then matches one of the
     three supported types (`UrError::UnknownType`).
  5. For a single part, it decodes minimal Bytewords (requiring at least 10 letters, even length
     and valid pairs) and checks CRC-32 (`UrError::BadChecksum`). It then unwraps one canonical
     CBOR byte string of 1 to `MAX_PAYLOAD_LEN` bytes with no tail (`UrError::Malformed`).
  6. For a multipart, it parses strict `<seqNum>-<seqLen>` as positive decimal `u32` values without
     signs or leading zeros, with `seqLen <= MAX_FRAGMENTS` (`UrError::Malformed`). It decodes
     minimal Bytewords and its CRC-32, then decodes a canonical 5-element CBOR array with non-empty
     `data` and no tail. It verifies that CBOR `seqNum` and `seqLen` match the text header. It also
     requires `messageLen` within `1..=65,541` and `seqLen == ceil(messageLen / data.len())`.
  7. Once every fragment resolves, it joins them and checks that all padding bytes after
     `messageLen` equal zero (`UrError::Malformed`). It verifies the message CRC-32
     (`UrError::BadChecksum`), then unwraps the canonical CBOR byte string of 1 to
     `MAX_PAYLOAD_LEN` bytes with no tail (`UrError::Malformed`).
- **Canonical CBOR (`cbor.rs`).** The decoder accepts only minimal-width unsigned integers up to
  `u32::MAX`, definite-length byte strings and 5-element arrays (`0x85`). It refuses non-canonical
  integer widths, 64-bit integer headers (`0x1b`), indefinite lengths, wrong major types, empty
  payloads and trailing bytes.
- **Reset rules (`decoder.rs`, `fountain_decoder.rs`).** An invalid part leaves decoder state
  unchanged before fountain ingestion. Message identity is the tuple
  `(ur_type, seq_len, message_len, checksum, fragment_len)`. A valid multipart part from another
  message returns `UrError::OtherMessage` and keeps the active scan. The decoder records distinct
  `seqNum` values for one other message. Once `SWITCH_AFTER_PARTS` (8) distinct parts arrive
  without an active part, the decoder switches to the new message. Repeated captures of one or two
  static parts never trigger a switch. Any active part clears the pending switch. The earlier
  foreign parts that counted toward a switch are dropped, while the eighth distinct part starts the
  new scan. The new message then completes from the parts that follow, which a looping animation
  repeats. A valid single-part UR, or a valid multipart part whose `seqLen` is 1 such as `1-1`,
  completes immediately and leaves any active scan untouched. Multipart completion, any reassembly
  failure or a call to
  `UrDecoder::reset` clears the decoder for the following scan. Repeating the previous `seqNum`
  returns current progress without running the part chooser. `UrDecoder::has_active` tells a
  scanner whether a multipart message still exists after a standalone completion or an error.
- **Routing concurrent scans.** `UrPart::parse` runs the same validation once, before a
  caller selects a decoder. It returns a complete standalone message or a validated
  `UrFragment`. Its `key()` uses the decoder's full identity, including the UR type, sequence
  length, message length, checksum and fragment length. Feed fragments to the matching
  decoder with `UrDecoder::receive_fragment`. It rejects a different key without advancing
  the switch count. `mixed_store_len()` reports retained mixed equations, which can grow
  before a new fragment is solved.
  The checksum is a routing hint. Callers still validate the completed message.
- **Duplicate replies.** `UrMessage::fingerprint` hashes the lowercase UR type, a zero byte and
  the decoded payload with SHA-256. A scanner can recognize a repeated reply across different
  fragment sizes without retaining its payload. The caller still validates the exchange.
- **Memory and mixed-part store (`fountain_decoder.rs`).** The peeling decoder holds solved
  fragments in a `BTreeMap<usize, Vec<u8>>` and mixed parts in a `BTreeMap<FragmentSet, Vec<u8>>`.
  It caps the mixed store at `4 * seq_len` (at most 4,096 entries) and drops new mixed entries once
  full. Mixed fragment bytes stay near four message sizes, up to 264 KiB. Solved fragments add up
  to one message size, up to 66 KiB. Fixed metadata adds a larger share at `seq_len = 1,024` on
  64-bit targets, even with 1-byte fragments. On the first valid part, `RandomSampler` allocates
  16 KiB for 1,024 `f64` probabilities and 1,024 `usize` aliases. Up to 4,096 mixed entries add
  512 KiB in 128-byte `FragmentSet` keys and 96 KiB in 24-byte `Vec` headers. Up to 1,024 solved
  entries add 32 KiB of keys and headers. Including `BTreeMap` node slack (up to 2x at half
  occupancy), steady-state decoder memory reaches roughly 1.1 to 2.1 MiB. Rebuilding `mixed_parts`
  during peeling, queuing reduced parts and reassembling the final message can briefly push peak
  memory to roughly 3 to 4 MiB.
- **Redaction.** `UrEncoder`, `UrDecoder`, `UrMessage`, `Received` and internal multipart structs
  (`RawPart`, `FountainPart`) omit payload and fragment bytes from their `Debug` output.

## QR codes (`src/qr/`)

The `qr` module encodes byte slices into QR Code Model 2 symbols (ISO/IEC 18004). It supports
versions 1 (`21x21`) through 40 (`177x177`) and all four error-correction levels (`L`, `M`, `Q`,
`H`).

- **Mode and version (`bits.rs`, `tables.rs`).** `choose_mode` picks Numeric for non-empty ASCII
  digits, Alphanumeric for non-empty text in the 45-character QR set and Byte otherwise, including
  empty slices. `pick_version` refuses `min_version` outside `1..=40` (`QrEncodeError::BadVersion`)
  and input over 7,089 bytes, the 40-L numeric maximum, before it scans the bytes
  (`QrEncodeError::TooLong`). It then picks the smallest version up to 40 that fits, or refuses
  with `TooLong`. Padding appends up to 4 terminator zero bits, aligns to a byte boundary and
  alternates `0xEC` and `0x11` bytes.
  `min_version` acts as a floor, because growing `seqNum` values lengthen later UR parts. A caller
  keeps every animation frame one size by passing the version that its longest part requires.
- **Error correction (`gf.rs`, `rs.rs`, `interleave.rs`, `tables.rs`).** Field arithmetic runs over
  GF(256) with primitive polynomial `0x11D` using compile-time log and doubled antilog tables.
  `tables.rs` holds ISO/IEC 18004:2015 Table 9 block splits and Annex E Table E.1 alignment
  coordinates. `interleave` splits data into short and long blocks and computes systematic
  Reed-Solomon parity with roots `alpha^0` through `alpha^(ec_count - 1)`. It then interleaves data
  bytes before parity bytes.
- **Matrix and masking (`matrix.rs`, `format.rs`, `mask.rs`).** `Matrix::new` places the three 7x7
  finder patterns with separators, alignment patterns (versions 2 through 40) and timing patterns
  on row 6 and column 6. It also places the dark module at `(8, size - 8)` and reserves format
  slots. For versions 7 through 40, it writes two 18-bit BCH(18, 6) version words using generator
  `0x1F25`. Codewords fill non-functional modules in two-column zigzag order, skipping column 6.
  `pick_best_mask` tries all 8 masks (ISO/IEC 18004 Table 10) and writes both 15-bit BCH(15, 5)
  format copies (generator `0x537`, mask `0x5412`). It scores ISO/IEC 18004:2015 section 7.8.3
  penalties (`N1=3`, `N2=3`, `N3=40`, `N4=10`). Rule 3 treats modules outside the symbol as light
  to reflect the quiet zone. It counts each `1011101` core bordered by four light modules on either
  side once. It picks the lowest score and breaks ties toward the lower mask index.
- **Output and refusals (`mod.rs`).** `QrCode` omits the quiet zone and exports `QUIET_ZONE = 4`
  for the renderer. `QrCode::is_dark` returns `false` outside the symbol, and `Debug` prints only
  `version`, `ec_level`, `mask` and `size`. The encoder refuses bad versions and oversized inputs,
  and omits ECI, Kanji, structured append and FNC1 modes.

## Reading frames (`src/scan/`)

The `scan` module reads QR Code Model 2 symbols from borrowed 8-bit grayscale camera frames.
The caller owns and clears the borrowed input. The reader puts the summed-area table,
binary mask, despeckled copy and any downsampled grayscale image in `zeroize::Zeroizing`
buffers. Each buffer wipes its allocation when it drops, including on unwind.

1. **Frame checks (`frame.rs`).** `Frame::new` refuses zero width or height (`Empty`), sides above
   `MAX_FRAME_SIDE` (`TooLarge`) and `stride < width` (`BadStride`). It also refuses buffers
   shorter than `stride * (height - 1) + width` via checked arithmetic (`ShortBuffer`), allowing
   tight final rows.
2. **Downsampling (`frame.rs`).** Frames within 1,920 pixels per side and `1,920 * 1,080`
   (2,073,600) total pixels stay borrowed without copying. Larger frames box-average down by the
   smallest integer step that fits both limits.
3. **Binarizing (`binarize.rs`).** An integer summed-area table (`u32`, max sum `528,768,000`)
   computes each local mean. The window half-width is `(min(width, height) / 16).clamp(4, 120)`. A
   pixel is dark when `px < min(mean * 86 / 100, mean.saturating_sub(8))`. Flat frames produce zero
   dark pixels.
4. **Finder search (`finder.rs`, `finder_store.rs`).** Every row scans for 1:1:3:1:1 runs spanning
   at least 7 pixels. Hits cross-check vertically and horizontally under a per-pass budget of
   `max(width * height * 2, 4,096)` pixels. Hits also cross-check both diagonals with a 1-pixel
   quantization floor. Once the average H/V span reaches 14 pixels, a hit that fails a diagonal
   check is dropped. Below 14 pixels, a diagonal step can skip a thin ring on a rotated finder, so
   such a hit stays but ranks lower. Active candidates merge inside an x-bucketed band and retire
   once scan rows pass below each centre. The store keeps up to 256 strongest candidates by
   replacing weaker entries once full. A hit that matches an active candidate merges into that
   candidate. When 128 active candidates fill the band, an unmatched hit first retires stale
   candidates. If the band is still full, it evicts the weakest. During the row scan, each entry a
   lookup, retirement or eviction visits draws 1 unit from the pass budget, matching one
   cross-checked pixel. A flood of look-alikes then pays for its store work too. The final retirement
   after the last row draws nothing and visits at most 32,768 entries.
5. **Triples and version (`triples.rs`).** The reader keeps the top 48 candidates seen at least
   twice. Candidates that passed the diagonal checks rank first. More hits and larger modules rank
   next. Ties break by Chebyshev distance `max(x, y)` so top and bottom-left corners stay grouped.
   The reader filters compatible pairs, tests triples and keeps the best 48
   near-right triples. It refuses module-size or leg ratios above `1.5` and `|cos(angle)| > 0.45`.
   It also refuses cross-product area below `1e-6` and dimension estimates outside `17.0..=185.0`.
   It orders top-left, top-right and bottom-left corners and estimates projective module size along
   each leg. Decoding tries at most 24 triples per pass and removes a decoded triple's three
   finders from the pool so consumed corners never block later codes. Each estimate snaps to
   `4v + 17` (`v` in `1..=40`). When the float estimate sits over `0.2` from an integer, the reader
   also checks the neighbor version.
6. **Alignment and sampling (`align.rs`, `align_check.rs`, `perspective.rs`, `mod.rs`).** For
   versions 2 through 40, the reader searches around the predicted bottom-right alignment at radii
   `3`, `7` and `14` modules. Each window radius clamps to `4..=128` pixels. Alignment hits pass
   1:1:1 bordered run checks, V/H cross-checks and a 5x5 grid-axis template check matching at least
   20 of 25 modules. Alignment searches in one `scan::read` call share a budget of 2,000,000 pixel
   reads. Each window row reserves its reads before the row scan starts. A row hit whose runs fit
   the module
   size reserves its largest possible cost first. The budget then gets back the reads the check
   didn't make. Once the budget runs out, later triples use the parallelogram corner.
   `Perspective::quad_to_quad` builds one 3x3 `f64` homography and falls back to a parallelogram
   corner when alignment misses or fails. It refuses singular (`|det| < 1e-12`) or non-finite
   transforms and any out-of-frame sample. Before sampling a full grid, the reader checks the 30
   format modules in both orientations. For versions 7 and up, it also checks the 36 version
   modules. It skips full-grid sampling when neither orientation decodes. Across both scan passes,
   one `scan::read` call caps sampling at 1,000,000 projected points. That cap also bounds grid
   decoding, because both scale with the modules sampled. Once the cap runs out, `scan::read`
   returns every payload already decoded.
7. **Grid decoding (`grid_decode.rs`, `rs_decode.rs`, `parse.rs`).** Format BCH(15, 5) and version
   BCH(18, 6) words decode across both copies within Hamming distance 3, refusing distance ties and
   version mismatches. Unmasked codewords de-interleave into blocks. Berlekamp-Massey, Chien search
   and Forney's algorithm correct up to `ec_per_block / 2` byte errors per block and re-check zero
   syndromes. The segment parser reads numeric, alphanumeric and byte modes up to 7,089 bytes. It
   refuses bad digit groups, alphanumeric pairs over 2,024, single codes over 44 and truncated
   counts. It also refuses unsupported mode nibbles (ECI, Kanji, structured append, FNC1 and
   reserved values). It refuses empty payloads, including all-zero streams and zero-count segments.
   An empty decode marks its finders used, skips majority retries and leaves results empty. The
   despeckle retry then still runs while the shared point budget remains. The parser stops at the
   `0000` terminator and ignores trailing bits and `0xEC` or `0x11` pad bytes.
8. **Retries and caps (`mod.rs`).** Each pass samples module centres on every attempted triple
   first. It then retries each failed triple with a 5-point inner majority sample when the module
   size is `1.8` pixels or larger. This order lets a clean code decode before damaged codes spend
   the budget on retries. A retry stops at its first out-of-frame sample. The reader decodes each
   orientation whose header pre-check passed, transposing the grid for mirrored frames. When the
   primary pass finds nothing on a dark frame and budget remains, `scan::read` runs one 3x3
   despeckle pass (`sum >= 5`) and rescans. Output deduplicates payloads and caps
   results at `MAX_CODES_PER_FRAME` (4).

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| `ur::MAX_PAYLOAD_LEN` | 65,536 bytes | This cap matches the offline envelope's 64 KiB limit. |
| UR CBOR message length | 65,541 bytes | This cap fits a 65,536-byte payload plus a 5-byte CBOR header. |
| `ur::MAX_FRAGMENTS` | 1,024 | This cap tracks every fragment inside one 1,024-bit `[u64; 16]` bitset. A 65,536-byte payload needs fragments of at least 65 bytes, and any stream declaring more than 1,024 fragments is refused. |
| `ur::MAX_PART_LEN` | 4,296 bytes | This cap matches a version 40-L alphanumeric QR code and bounds the stack buffer. |
| `ur::MIN_FRAGMENT_LEN` | 10 bytes | This floor matches `bc-ur` and stops tiny fragments from multiplying parts. |
| `ur::MAX_FRAGMENT_LEN` | 2,048 bytes | This cap guarantees every emitted UR part fits inside `MAX_PART_LEN` (4,296 bytes). |
| Mixed-part store cap | `4 * seq_len` (max 4,096) | This cap bounds mixed fragment bytes to 264 KiB and total steady-state decoder memory to roughly 1.1 to 2.1 MiB on 64-bit targets. |
| `ur::SWITCH_AFTER_PARTS` | 8 distinct parts | Distinct valid parts of one other message allow mid-scan switching without letting static foreign parts wipe progress. |
| `UrEncoder` `seqNum` restart | 65,535 | This restart keeps `u16`-limited readers decoding during long animations. |
| QR versions and `qr::QUIET_ZONE` | 1 to 40, 4 modules | ISO/IEC 18004 Model 2 defines these symbol sizes and border widths. |
| QR payload cap (40-L) | 7,089 / 4,296 / 2,953 | ISO/IEC 18004 Table 7 defines these numeric, alphanumeric and byte maximums. |
| Scan decoded payload | 1 to 7,089 bytes | The reader refuses empty payloads and skips their majority retries, so the despeckle retry still runs while the point budget holds. |
| `scan::MAX_FRAME_SIDE` | 4,096 pixels | This cap bounds input frame width and height before downsampling. |
| Scan working image | 1,920 side, 2,073,600 px | This cap bounds per-frame work, memory and `u32` integral sums. |
| Binarize half-window | 4 to 120 pixels | This clamp adapts to lighting gradients without extreme window sizes. |
| Finder cross-check budget | `max(2 * w * h, 4,096)` units / pass | Each pass gets its own budget. A cross-checked pixel and a store entry visit each cost 1 unit, so striped frames and look-alike floods both stop. |
| Finder, pool and triple caps | 128 active, 256 stored, 48 pool, 48 / 24 triples per pass | Each `scan_binary` pass caps active candidates, retained candidates, triple pairing and decode attempts separately. |
| Scan point budget | 1,000,000 points per `scan::read` | One shared budget spans both passes. It bounds grid sampling and decoding, which scale with the modules sampled. |
| Alignment search radius | 4 to 128 pixels | This clamp bounds local windows across three module multiples (`3`, `7`, `14`). |
| Alignment pixel budget | 2,000,000 reads per `scan::read` | One shared budget spans both passes, so a hostile frame can't force an alignment search on every attempt. |
| `scan::MAX_CODES_PER_FRAME` | 4 payloads | This cap bounds distinct decoded payloads returned from one frame. |

### Residual

- **No inverted codes.** Binarization expects dark modules on a light background and never retries
  light-on-dark QR codes.
- **No ECI, Kanji, structured append or FNC1.** Both `qr` and `scan` handle only numeric,
  alphanumeric and byte modes, and `scan` refuses any other mode nibble.
- **One homography.** Sampling fits one planar homography per triple, so curved screens, crumpled
  paper or severe lens barrel distortion can fail to sample.
- **Model 2 only.** The encoder and reader handle QR Code Model 2 only and omit Micro QR and Model
  1 symbols.
- **Single-segment encoding.** `QrCode::encode` chooses one mode for the whole payload instead of
  splitting mixed text into multiple segments.
- **Scale-1 noise and heavy blur.** Five-point voting activates only at module sizes of `1.8`
  pixels or larger, and 3x3 despeckle can erase 1-pixel modules after a failed primary pass. Severe
  blur or contrast below the adaptive threshold can miss finders.
- **Active band cap.** `FinderStore` keeps at most 128 active candidates in its sliding row band.
  With 128 or more finder-like shapes alive in one band of rows, later hits can evict a real
  finder before its count reaches 2. A QR code in those rows then fails to read. A hostile screen
  can hide a code this way, much like omitting the code completely.
- **Candidate pool cap.** Triple selection takes only the 48 strongest candidates. Real finder
  shapes that outrank a code's own finders fill the pool, and the code then fails to read. Shapes
  that pass the diagonal checks outrank shapes that fail them. Shapes with more hits or larger
  modules rank next, so 48 of them can hide a code at any scale. A hostile screen gains nothing
  from this beyond omitting the code.
- **Decode attempt cap.** Each pass tries at most 24 triples, best geometry first. Ties go to the
  triple with more hits. Twelve finder shapes in a 4 by 3 lattice give at least 24 exact
  right-angle triples. When those shapes are larger than a code's own finders, they take every attempt, and
  the code fails to read. A hostile screen gains nothing from this beyond omitting the code.
- **Forged parts of the active message.** A part can copy the active message's type, `seqLen`,
  message length, checksum and fragment length but carry other bytes. The decoder then counts it as
  an active part. The message checksum fails only once every fragment resolves, and that failure
  clears the scan. A screen that shows the active animation can wipe the scan this way. UR parts
  carry no authentication, and `bc-ur` behaves the same way.
- **Damaged codes.** A damaged code with valid format words spends points on its grids before
  Reed-Solomon correction fails. Empty codes also spend centre-grid points before refusal, though
  they skip majority retries. About 15 damaged version-40 codes in one frame use up the point
  budget, and a later clean code in that frame then fails to read. The despeckle pass also needs
  points left over.
- **Buffer lifetime.** On drop the reader wipes the summed-area table, both binary masks and
  any downsampled image. The caller owns the borrowed frame and returned payloads. The crate
  leaves those bytes, QR module grids and solved or mixed UR fragments unwiped. The UR
  parser also leaves its lowercase stack copy, Bytewords-decoded CBOR bodies and copied
  fragment data unwiped. The decoder copies the payload out of the reassembled CBOR
  message without wiping that message. A one-fragment fountain reply also makes this
  joined copy. The crate draws no randomness. Keep backup words and private keys out of
  QR codes.

## Tests

- **UR unit tests (`src/ur/tests_*.rs`).** These tests check CRC-32, minimal Bytewords, canonical
  CBOR, `Xoshiro256**`, `RandomSampler`, Fisher-Yates shuffle, degree and fragment selection and
  float clamping at `1.0`. They also check `FragmentSet`, partitioning, fountain encoding and
  decoding, single-part and multipart URs, duplicate skipping, the `4 * seq_len` cap and the 65,535
  restart. Vectors come from Blockchain Commons' `bc-ur` `test/test.cpp` (commit
  `4479fb81b2350ae8bafa042a5572b9c64c2c32ca`) and BCR-2020-006.
- **QR unit and integration tests (`src/qr/*.rs`, `tests/qr_vectors.rs`, `tests/qr_capacity.rs`).**
  These tests check GF(256), Reed-Solomon parity, block layouts, interleaving, version 7 version
  bits and non-functional module counts across all 40 versions. They also check 40-L capacity
  edges, `min_version` pinning, out-of-bounds `is_dark` and redacted `Debug`. Vectors come from
  ZXing `EncoderTestCase` (commit `f9e9b43b48aeccadda7be770bacba2a9e2d247ca`),
  `kennytm/qrcode-rust` (commit `6f45f7ed65a8be7bd8fd78f4d4a4db75cb0e0bac`) and ISO/IEC 18004:2015
  Annex I, Annex C, Annex D and Table 7. For `"01234567"` at version 1-M, quiet-zone rule 3 gives
  mask 2 penalty 1,037 and mask 0 penalty 1,057. The encoder therefore reproduces Annex I's mask 2
  directly. The two ZXing `f9e9b43` mask-0 vectors first verify both Annex C format copies for the
  chosen mask. Those words are `0x0762` for H mask 4 and `0x5E7C` for M mask 2. They then re-mask
  only the data modules to mask 0 because that ZXing revision treats out-of-bounds rule-3 checks as
  non-light.
- **UR integration tests (`tests/ur_*.rs`, `tests/common_ur/mod.rs`).** These tests run round trips
  across all three types, sizes up to `MAX_PAYLOAD_LEN` and fragment lengths `10`, `100`, `200` and
  `400`. They check dropped parts, mixed-only recovery, reversed and permuted streams, duplicates,
  case folding, foreign-part rejection and changed fragment lengths. They also check distinct
  8-part switching, repeated or alternating static foreign parts, forged and valid `1-1`
  multiparts and single-part scans leaving multipart state intact. `ur_scanning.rs` checks
  `has_active()` and verifies that fingerprints include both type and payload. `ur_routing.rs`
  checks part validation, stream keys, width mismatches and mixed counts. Further tests check
  strict error precedence, non-canonical CBOR, bad padding, bad checksums and `Debug` redaction.
- **Scan unit and integration tests (`src/scan/*.rs`, `tests/scan_*.rs`, `tests/common_qr/mod.rs`).**
  A unit test checks all four full-frame buffers for wipe guards. Other tests check
  Reed-Solomon correction up to `t` errors and refusal beyond `t`, segment
  parsing, BCH damage, version mismatch and reference matrices. They also check frame validation,
  4K downsampling, flat and gradient binarizing and the cross-check budget on hostile striped
  frames, eviction floods and retiring floods. A store test counts each entry visit exactly, and
  a budget test checks that a refused alignment budget stays refused. Integration suites test
  scales 1 through 8, 900-character UR codes, non-tight strides, 1080p and 4K frames and version
  40 at scale 2. They also test noise with pixel flips, low contrast, gradients, 3x3 blur,
  rotations, fractional-scale rotated renders, mild keystone and mirroring. Refusal and
  starvation suites test blank frames, decoy floods, open-corner look-alikes, zero-heavy
  look-alikes, multi-code rows, deduplication, hostile v40 decoys and the 4-payload cap.
  Empty-payload tests check all-zero streams and grids, zero-count segments, encoded empty QR
  codes and striped three-finder decoys. They also read noisy codes beside a striped decoy or
  three empty version-40 codes.
  Budget tests run a checkerboard frame that uses up the alignment budget and count its real reads.
  Striped frames at 10 and 2 pixels a module check that alignment searches pay only for pixels
  read. The tests also read a clean code placed after twelve damaged codes, and a clean
  version-40 code after three damaged codes. They stop damaged version-40 codes at the point
  budget.
- **End-to-end tests (`tests/end_to_end.rs`).** These tests encode 5,000-byte `ur:frost-envelope`
  (fragment cap 200) and `ur:crypto-psbt` (fragment cap 400) payloads as level-L QR animations with
  one `min_version`. They render each frame at scale 3 with deterministic noise, drop every fourth
  frame, scan with `scan::read` and verify exact UR completion. They also run BCR-2020-006's PSBT
  vector as a single-part `ur:psbt` and verify that empty frames leave decoder progress unchanged.
- **Crate doc test (`src/lib.rs`).** The doc test encodes a payload, builds a `QrCode` from its
  first part and decodes that part again with `UrDecoder`.

## Fuzzing

Two `cargo-fuzz` targets live in the separate `wallet-tools/fuzz/` workspace so `libfuzzer-sys`
stays out of `wallet/Cargo.lock`.

- **`ur_decode` (`wallet-tools/fuzz/fuzz_targets/ur_decode.rs`).** The first byte picks one of two
  modes. Mode 0 splits raw bytes on newlines into one `UrDecoder`, checking for panics and
  completed payloads within `1..=MAX_PAYLOAD_LEN`. Mode 1 encodes a payload of 1 to 4,096 bytes at
  max fragment length 10 to 255 under one of the three UR types. It generates up to
  `3 * fragment_count` parts, drops, repeats, reorders and optionally alters one byte of one part.
  It can also interleave up to 255 parts of a second message, so the switch rule runs. It feeds
  the stream to `UrDecoder` and asserts every completed payload matches one of the two payloads
  and the type.
- **`qr_scan` (`wallet-tools/fuzz/fuzz_targets/qr_scan.rs`).** The first byte picks one of three
  modes (`mode % 3`). Mode 0 builds grayscale frames up to `MAX_FRAME_SIDE` (4,096) pixels a side.
  Most raw inputs derive valid strides to reach both downsampling and QR-sized frames. One eighth
  pass raw input dimensions and stride so `Frame::new` refusals stay reachable. Mode 0 calls
  `scan::read` and checks payload count and 1-to-7,089-byte bounds. Mode 1 encodes fuzz bytes at a
  chosen error-correction level, renders at scale 2 and calls `scan::read`. It asserts no read for
  empty input and an exact round-trip for non-empty input. Mode 2 encodes fuzz bytes at a chosen
  level, flips up to 64 modules across the symbol and renders at scale 2. It checks payload count
  and 1-to-7,089-byte bounds, and checks the same rule when zero modules flip.

Run both targets from `wallet-tools/fuzz/`.

```sh
cargo +nightly fuzz run --fuzz-dir . ur_decode
cargo +nightly fuzz run --fuzz-dir . qr_scan
```
