//! These tests lay out and draw secret text, check it pixel by pixel against the plain text path,
//! and check what the secret path refuses.

#![forbid(unsafe_code)]

use ofw_font::{
    layout_line, Font, GlyphCache, SecretGlyphCache, SecretTextError, MAX_SECRET_BYTES,
    MAX_SECRET_PX, REGULAR,
};
use ofw_raster::{draw_mask, Canvas, Color, PixelFormat, PixelLayout, Rect, Surface};
use ofw_secret::Secret;

/// This is body text at 2x.
const PX: f32 = 26.0;
const WIDTH: u32 = 190;
const HEIGHT: u32 = 40;
/// Padding bytes start as this value, so a test sees any write past a row's pixels.
const PADDING: u8 = 0xA5;
const INK: Color = Color {
    r: 0x10,
    g: 0x2F,
    b: 0x3B,
    a: 230,
};
const PAPER: Color = Color::hex(0xF4E1C8);
/// The pen starts on a fractional pixel, so rounding shows.
const X: f32 = 3.4;
const BASELINE: f32 = 29.6;
const WORDS: &str = "abandon zoo 42 W/x~";

fn font() -> Font<'static> {
    Font::parse(REGULAR).expect("the Regular face parses")
}

/// `plain` draws `text` on a canvas through the plain path, one glyph per character, each glyph
/// on the whole pixel nearest its pen position.
fn plain(text: &str) -> Canvas {
    let font = font();
    let mut canvas = Canvas::new(WIDTH, HEIGHT).unwrap();
    canvas.clear(PAPER);
    let mut cache = GlyphCache::new();
    for placed in layout_line(&font, text, PX).glyphs {
        let glyph = cache.glyph(&font, placed.id, PX);
        let left = (X + placed.x).round() as i32 + glyph.left;
        let top = BASELINE.round() as i32 + glyph.top;
        draw_mask(&mut canvas, &glyph.mask, left, top, INK);
    }
    canvas
}

fn decode(format: PixelFormat, bytes: &[u8]) -> u32 {
    let [b0, b1, b2, b3] = [bytes[0], bytes[1], bytes[2], bytes[3]];
    match format {
        PixelFormat::Rgba8888 => u32::from_be_bytes([b3, b0, b1, b2]),
        PixelFormat::Bgra8888 => u32::from_be_bytes([b3, b2, b1, b0]),
    }
}

/// `secret` draws `text` through the secret path on a surface with `layout` and [`PADDING`]
/// padding bytes. It returns the surface's bytes.
fn secret(cache: &SecretGlyphCache, text: &[u8], layout: PixelLayout) -> Vec<u8> {
    let mut bytes = vec![PADDING; (layout.stride * layout.height) as usize];
    let mut surface = Surface::new(&mut bytes, layout).unwrap();
    surface.clear(PAPER);
    let run = cache.layout(&Secret::from_bytes(text)).unwrap();
    run.draw(&mut surface, X, BASELINE, INK);
    bytes
}

/// `assert_matches` checks every pixel of `bytes` against `canvas`, and every padding byte
/// against [`PADDING`].
fn assert_matches(bytes: &[u8], layout: PixelLayout, canvas: &Canvas, text: &str) {
    let row = WIDTH as usize * 4;
    for (y, line) in (0..).zip(bytes.chunks(layout.stride as usize)) {
        for (x, pixel) in (0..).zip(line[..row].chunks(4)) {
            let actual = decode(layout.format, pixel);
            assert_eq!(
                actual,
                canvas.pixel(x, y),
                "{text:?} at ({x}, {y}) in {layout:?}"
            );
        }
        assert!(line[row..].iter().all(|&byte| byte == PADDING));
    }
}

fn layout(stride: usize, format: PixelFormat) -> PixelLayout {
    PixelLayout {
        width: WIDTH,
        height: HEIGHT,
        stride: stride as u32,
        format,
    }
}

#[test]
fn secret_text_on_a_surface_matches_plain_text_on_a_canvas() {
    let expected = plain(WORDS);
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let row = WIDTH as usize * 4;
    for format in [PixelFormat::Rgba8888, PixelFormat::Bgra8888] {
        for stride in [row, row + 1, row + 5] {
            let layout = layout(stride, format);
            let bytes = secret(&cache, WORDS.as_bytes(), layout);
            assert_matches(&bytes, layout, &expected, WORDS);
        }
    }
}

/// Each byte of the alphabet draws alone, so a byte that picked another byte's glyph shows.
#[test]
fn every_byte_of_the_alphabet_draws_its_own_glyph() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let layout = layout(WIDTH as usize * 4, PixelFormat::Rgba8888);
    for byte in b' '..=b'~' {
        let text = char::from(byte).to_string();
        let bytes = secret(&cache, &[byte], layout);
        assert_matches(&bytes, layout, &plain(&text), &text);
    }
}

#[test]
fn a_secret_run_is_as_wide_as_the_plain_line() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    for text in ["abandon", "zoo", "AV", "Wave-7!~", ""] {
        let run = cache.layout(&Secret::from_bytes(text.as_bytes())).unwrap();
        assert_eq!(run.width(), layout_line(&font, text, PX).width, "{text}");
    }
}

#[test]
fn every_printable_ascii_byte_lays_out() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let alphabet: Vec<u8> = (b' '..=b'~').collect();
    assert!(cache.layout(&Secret::from_bytes(&alphabet)).is_ok());
}

#[test]
fn a_byte_outside_the_alphabet_is_refused() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let texts: [&[u8]; 8] = [
        "café".as_bytes(),
        "•".as_bytes(),
        b"ab\ncd",
        b"tab\there",
        b"\x1f",
        b"\x7f",
        b"\x00",
        b"\xff",
    ];
    for text in texts {
        let refused = cache.layout(&Secret::from_bytes(text)).map(|_| ());
        assert_eq!(refused, Err(SecretTextError::OutsideAlphabet), "{text:?}");
    }
}

#[test]
fn text_over_the_limit_is_refused() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let longest = Secret::from_bytes(&[b'a'; MAX_SECRET_BYTES]);
    assert!(cache.layout(&longest).is_ok());
    let over = Secret::from_bytes(&[b'a'; MAX_SECRET_BYTES + 1]);
    assert_eq!(
        cache.layout(&over).map(|_| ()),
        Err(SecretTextError::TooLong)
    );
}

#[test]
fn a_bad_size_is_refused() {
    let font = font();
    for px in [0.0, -PX, f32::NAN, f32::INFINITY, MAX_SECRET_PX.next_up()] {
        let refused = SecretGlyphCache::new(&font, px).map(|_| ());
        assert_eq!(refused, Err(SecretTextError::Size), "{px} px");
    }
    assert!(SecretGlyphCache::new(&font, MAX_SECRET_PX).is_ok());
}

#[test]
fn debug_never_shows_the_text() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let run = cache.layout(&Secret::from_bytes(b"abandon")).unwrap();
    assert_eq!(format!("{run:?}"), "SecretRun(..)");
    assert_eq!(format!("{run:#?}"), "SecretRun(..)");
    let shown = format!("{cache:?}");
    assert!(shown.starts_with("SecretGlyphCache"), "{shown}");
    assert!(!shown.contains("abandon"), "{shown}");
    let refused = cache.layout(&Secret::from_bytes(b"aband\non")).unwrap_err();
    assert_eq!(format!("{refused:?}"), "OutsideAlphabet");
}

#[test]
fn a_drawn_run_lands_inside_the_clip_only() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let layout = layout(WIDTH as usize * 4, PixelFormat::Rgba8888);
    let mut bytes = vec![0; (layout.stride * HEIGHT) as usize];
    let mut surface = Surface::new(&mut bytes, layout).unwrap();
    surface.push_clip(Rect::new(0.0, 0.0, 20.0, 40.0));
    let run = cache.layout(&Secret::from_bytes(b"mmmmmm")).unwrap();
    run.draw(&mut surface, X, BASELINE, INK);
    let inked = |x: usize| {
        bytes
            .chunks(layout.stride as usize)
            .any(|row| row[x * 4 + 3] != 0)
    };
    assert!((0..20).any(inked));
    assert!(!(20..WIDTH as usize).any(inked));
}

#[test]
fn a_position_that_isnt_a_number_draws_nothing() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    // Descenders land on positive rows if a NaN baseline turns into zero.
    let run = cache.layout(&Secret::from_bytes(b"abandon gyp")).unwrap();
    let layout = layout(WIDTH as usize * 4, PixelFormat::Rgba8888);
    let positions = [
        (f32::NAN, BASELINE),
        (X, f32::NAN),
        (f32::INFINITY, BASELINE),
        (X, f32::INFINITY),
        (f32::NEG_INFINITY, BASELINE),
        (X, f32::NEG_INFINITY),
    ];
    for (x, baseline) in positions {
        let mut bytes = vec![0; (layout.stride * HEIGHT) as usize];
        run.draw(
            &mut Surface::new(&mut bytes, layout).unwrap(),
            x,
            baseline,
            INK,
        );
        assert!(bytes.iter().all(|&byte| byte == 0), "({x}, {baseline})");
    }
}

#[test]
fn huge_finite_positions_draw_nothing_without_panicking() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let run = cache.layout(&Secret::from_bytes(b"abandon gyp")).unwrap();
    let layout = layout(WIDTH as usize * 4, PixelFormat::Rgba8888);
    for (x, baseline) in [(-3e9_f32, -3e9_f32), (3e9_f32, 3e9_f32)] {
        let mut bytes = vec![0; (layout.stride * HEIGHT) as usize];
        run.draw(
            &mut Surface::new(&mut bytes, layout).unwrap(),
            x,
            baseline,
            INK,
        );
        assert!(bytes.iter().all(|&byte| byte == 0), "({x}, {baseline})");
    }
}

#[test]
fn an_empty_run_draws_nothing() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let run = cache.layout(&Secret::from_bytes(b"")).unwrap();
    assert_eq!(run.width(), 0.0);
    let layout = layout(WIDTH as usize * 4, PixelFormat::Rgba8888);
    let mut bytes = vec![0; (layout.stride * HEIGHT) as usize];
    run.draw(
        &mut Surface::new(&mut bytes, layout).unwrap(),
        X,
        BASELINE,
        INK,
    );
    assert!(bytes.iter().all(|&byte| byte == 0));
}

#[test]
fn secret_text_errors_explain_themselves_without_leaking_input() {
    let font = font();
    let bad_size = SecretGlyphCache::new(&font, 999.0).unwrap_err().to_string();
    assert_eq!(
        bad_size,
        "the size is outside the secret glyph cache's range"
    );
    assert!(!bad_size.contains("999"));

    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let long_input = Secret::from_bytes(&[b'z'; MAX_SECRET_BYTES + 1]);
    let too_long = cache.layout(&long_input).unwrap_err().to_string();
    assert_eq!(too_long, "the secret text is too long for one run");
    assert!(!too_long.contains("zzz"));
    assert!(!too_long.contains(&(MAX_SECRET_BYTES + 1).to_string()));

    let bad_input = Secret::from_bytes(b"abandon\x1fzoo");
    let outside = cache.layout(&bad_input).unwrap_err().to_string();
    assert_eq!(outside, "the secret text holds a byte outside its alphabet");
    assert!(!outside.contains("abandon"));
    assert!(!outside.contains("zoo"));
    assert!(!outside.contains('\x1f'));
}

/// `SECRET_SOURCE` holds the production source file that the name scans inspect.
const SECRET_SOURCE: &str = include_str!("../src/secret.rs");

/// `is_scannable_source` checks that `source` holds ASCII bytes only and omits a leading `#!`
/// prefix.
fn is_scannable_source(source: &str) -> bool {
    source.is_ascii() && !source.starts_with("#!")
}

#[test]
fn the_scanned_secret_source_is_ascii_without_a_shebang() {
    assert!(
        is_scannable_source(SECRET_SOURCE),
        "secret.rs must hold ASCII bytes only and omit a leading #! prefix"
    );
    assert!(is_scannable_source("let a = 1;\n"));
    assert!(!is_scannable_source("let a = 1; // 1024 \u{00D7} 5\n"));
    assert!(!is_scannable_source("return\u{200E}Vec::new();\n"));
    assert!(!is_scannable_source("\u{FEFF}let a = 1;\n"));
    assert!(!is_scannable_source("#!/usr/bin/env rust\nlet a = 1;\n"));
    assert!(!is_scannable_source("#![allow(dead_code)]\nlet a = 1;\n"));
}

/// These identifiers name plain text helpers, unwiped containers, allocating helpers and
/// formatting, printing or panicking macros. `Box` and `clone` stay off the list because
/// `secret.rs` uses `Box<[Glyph]>` for the public cache and `font.clone()` for the public font.
const UNWIPED: [&str; 49] = [
    "ellipsize",
    "wrap",
    "display_safe",
    "layout_line",
    "String",
    "format",
    "format_args",
    "write",
    "writeln",
    "to_string",
    "to_string_lossy",
    "to_owned",
    "to_vec",
    "Vec",
    "vec",
    "collect",
    "to_ascii_lowercase",
    "to_ascii_uppercase",
    "to_lowercase",
    "to_uppercase",
    "repeat",
    "concat",
    "join",
    "into_vec",
    "into_boxed_slice",
    "into_boxed_str",
    "Rc",
    "Arc",
    "Cow",
    "HashMap",
    "HashSet",
    "BTreeMap",
    "BTreeSet",
    "VecDeque",
    "println",
    "eprintln",
    "print",
    "eprint",
    "dbg",
    "panic",
    "assert",
    "assert_eq",
    "assert_ne",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "todo",
    "unimplemented",
    "unreachable",
];

/// The secret path must never reach the plain path's text helpers or unwiped containers. The scan
/// checks direct names in `secret.rs` only, so a review still has to catch an indirect copy.
#[test]
fn the_secret_path_never_names_a_string_helper() {
    assert!(is_scannable_source(SECRET_SOURCE));
    for name in UNWIPED {
        assert!(!names(SECRET_SOURCE, name), "secret.rs names {name}");
    }
}

/// These identifiers build a `Mask` or per-glyph outline, whose buffers sit in plain memory that
/// nothing wipes.
const MASK_MAKERS: [&str; 12] = [
    "draw_glyph",
    "from_path",
    "into_mask",
    "fill_path",
    "Mask",
    "Coverage",
    "GlyphCache",
    "outline",
    "decode",
    "to_path",
    "Outline",
    "Path",
];

/// The secret path gets its masks only from `draw_printable_ascii`, which takes a font and a size
/// and no text. The scan checks direct names in `secret.rs` only, so a review still has to catch
/// an indirect copy.
#[test]
fn the_secret_path_never_builds_a_mask_from_its_text() {
    assert!(is_scannable_source(SECRET_SOURCE));
    for name in MASK_MAKERS {
        assert!(!names(SECRET_SOURCE, name), "secret.rs names {name}");
    }
    assert!(names(SECRET_SOURCE, "draw_printable_ascii"));
}

/// Each pair holds Rust source that exposes the named identifier outside comments and literals.
const FOUND_IN_CODE: &[(&str, &str)] = &[
    ("wrap (x)", "wrap"),
    ("let v = Vec::<u8>::new();", "Vec"),
    ("format!(\"{x}\")", "format"),
    ("/* ok */ Vec::new()", "Vec"),
    ("Vec::new() // ok", "Vec"),
    ("let c = '\"'; let v = Vec::new();", "Vec"),
    ("fn f<'a>(_: &'a Vec<u8>) {}", "Vec"),
    ("// ok\r\nlet v = Vec::new();\r\n", "Vec"),
    ("// note\r \"\nlet v = Vec::new();\n// \"\n", "Vec"),
    (
        "discard!('r\"\\\"\");\nlet _copy = text.as_bytes().to_vec();\ndiscard!('\"');",
        "to_vec",
    ),
    ("let _ = stringify!(r#r#\"\"); let v = Vec::new();", "Vec"),
    ("discard!('r#r#\"\"); let v = Vec::new();", "Vec"),
    (
        "discard!(0r\"\\\"\");\nlet _copy = text.as_bytes().to_vec();\ndiscard!('\"');",
        "to_vec",
    ),
    (
        "discard!(\"\"r\"\\\"\"); let _copy = text.as_bytes().to_vec(); discard!('\"');",
        "to_vec",
    ),
    (
        "discard!(b\"\"r\"\\\"\"); let _copy = text.as_bytes().to_vec(); discard!('\"');",
        "to_vec",
    ),
    (
        "discard!(c\"\"r\"\\\"\"); let _copy = text.as_bytes().to_vec(); discard!('\"');",
        "to_vec",
    ),
    (
        "discard!('a'r\"\\\"\"); let _copy = text.as_bytes().to_vec(); discard!('\"');",
        "to_vec",
    ),
    (
        "discard!('\\''r\"\\\"\"); let _copy = text.as_bytes().to_vec(); discard!('\"');",
        "to_vec",
    ),
    (
        "discard!(b'a'r\"\\\"\"); let _copy = text.as_bytes().to_vec(); discard!('\"');",
        "to_vec",
    ),
    (
        "discard!(b'\\''r\"\\\"\"); let _copy = text.as_bytes().to_vec(); discard!('\"');",
        "to_vec",
    ),
    (
        "discard!(r#\"\"#r\"\\\"\"); let _copy = text.as_bytes().to_vec(); discard!('\"');",
        "to_vec",
    ),
    (
        "discard!(br#\"\"#r\"\\\"\"); let _copy = text.as_bytes().to_vec(); discard!('\"');",
        "to_vec",
    ),
    (
        "discard!(cr#\"\"#r\"\\\"\"); let _copy = text.as_bytes().to_vec(); discard!('\"');",
        "to_vec",
    ),
    ("discard!(\"\"r#Vec);", "Vec"),
    ("discard!(\"x\"\u{200E}Vec);", "Vec"),
    ("return\u{0085}Vec::new();", "Vec"),
    ("return\u{200E}Vec::new();", "Vec"),
    ("return\u{200F}Vec::new();", "Vec"),
    ("return\u{2028}Vec::new();", "Vec"),
    ("return\u{2029}Vec::new();", "Vec"),
    ("let s = r\"\\\"; let v = Vec::new();", "Vec"),
    ("let s = br\"\\\"; let v = Vec::new();", "Vec"),
    ("let s = cr\"\\\"; let v = Vec::new();", "Vec"),
    ("let s = r#\"a \" b\"#; let v = Vec::new();", "Vec"),
    ("let s = br#\"a \" b\"#; let v = Vec::new();", "Vec"),
    ("let s = cr#\"a \" b\"#; let v = Vec::new();", "Vec"),
    ("let s = r##\"a \"# b\"##; let v = Vec::new();", "Vec"),
    ("let s = br##\"a \"# b\"##; let v = Vec::new();", "Vec"),
    ("let s = cr##\"a \"# b\"##; let v = Vec::new();", "Vec"),
    ("let v = r#Vec::new();", "Vec"),
    ("let _ = stringify!(br#Vec);", "Vec"),
];

/// Each pair holds Rust source where the named identifier appears only inside another identifier,
/// a comment, a lifetime or a literal.
const ABSENT_FROM_CODE: &[(&str, &str)] = &[
    ("let Vec\u{301} = 1;", "Vec"),
    ("x.unwrap()", "wrap"),
    ("StringBuilder::new()", "String"),
    ("path.to_string_lossy()", "to_string"),
    ("/// See layout_line.\nlet a = 1;", "layout_line"),
    ("let a = 1; // Vec", "Vec"),
    ("/* Vec */ let a = 1;", "Vec"),
    ("/* outer /* inner */ Vec */ let a = 1;", "Vec"),
    ("let s = \"Vec\";", "Vec"),
    ("let s = \"\\\"Vec\\\"\";", "Vec"),
    ("let s = r#\"a \" Vec \" b\"#;", "Vec"),
    ("let s = br#\"a \" Vec \" b\"#;", "Vec"),
    ("let s = cr#\"a \" Vec \" b\"#;", "Vec"),
    ("let s = r##\"a \"# Vec \" b\"##;", "Vec"),
    ("let s = br##\"a \"# Vec \" b\"##;", "Vec"),
    ("let s = cr##\"a \"# Vec \" b\"##;", "Vec"),
    ("let s = b\"Vec\";", "Vec"),
    ("let s = c\"Vec\";", "Vec"),
    ("let c = 'x';", "x"),
    ("let c = b'x';", "x"),
    ("discard!(\"x\"Vec);", "Vec"),
    ("discard!(b\"x\"Vec);", "Vec"),
    ("discard!(c\"x\"Vec);", "Vec"),
    ("discard!('x'Vec);", "Vec"),
    ("discard!('\\''Vec);", "Vec"),
    ("discard!(b'x'Vec);", "Vec"),
    ("discard!(b'\\''Vec);", "Vec"),
    ("discard!(r#\"x\"#Vec);", "Vec"),
    ("discard!(br#\"x\"#Vec);", "Vec"),
    ("discard!(cr#\"x\"#Vec);", "Vec"),
    ("let s =\u{0085}r#\"a \" Vec \" b\"#;", "Vec"),
    ("let s =\u{200E}r#\"a \" Vec \" b\"#;", "Vec"),
    ("let s =\u{200F}r#\"a \" Vec \" b\"#;", "Vec"),
    ("let s =\u{2028}r#\"a \" Vec \" b\"#;", "Vec"),
    ("let s =\u{2029}r#\"a \" Vec \" b\"#;", "Vec"),
    ("fn f<'Vec>(_: &'Vec u8) {}", "Vec"),
    ("// Vec\r\nlet a = 1;\r\n", "Vec"),
    ("// ok\rlet v = Vec::new();\r", "Vec"),
    ("// Vec\rlet a = 1;\n", "Vec"),
    ("// Vec\rlet a = 1;\r", "Vec"),
];

#[test]
fn the_name_scan_finds_whole_identifiers_in_code_only() {
    for &(code, name) in FOUND_IN_CODE {
        assert!(names(code, name), "{name} missing from {code:?}");
    }
    for &(code, name) in ABSENT_FROM_CODE {
        assert!(!names(code, name), "{name} matched in {code:?}");
    }
}

/// `names` says whether `code` holds `name` as a whole identifier outside comments and literals.
fn names(code: &str, name: &str) -> bool {
    let stripped = strip_comments_and_literals(code);
    stripped
        .split(|c: char| !is_ident_char(c))
        .any(|word| word == name)
}

/// Rust treats left-to-right and right-to-left marks as whitespace, though `char::is_whitespace`
/// excludes both marks.
const LEFT_TO_RIGHT_MARK: char = '\u{200E}';
const RIGHT_TO_LEFT_MARK: char = '\u{200F}';

fn is_whitespace(c: char) -> bool {
    c.is_whitespace() || c == LEFT_TO_RIGHT_MARK || c == RIGHT_TO_LEFT_MARK
}

fn is_ident_start(c: char) -> bool {
    !is_whitespace(c) && (c.is_ascii_alphabetic() || c == '_' || !c.is_ascii())
}

fn is_ident_char(c: char) -> bool {
    !is_whitespace(c) && (c.is_ascii_alphanumeric() || c == '_' || !c.is_ascii())
}

fn ident_end(chars: &[char], mut i: usize) -> usize {
    while i < chars.len() && is_ident_char(chars[i]) {
        i += 1;
    }
    i
}

/// `strip_comments_and_literals` replaces comments, lifetimes and literals with spaces so
/// identifier tokens on either side never merge.
fn strip_comments_and_literals(code: &str) -> String {
    let normalized = code.replace("\r\n", "\n");
    let chars: Vec<char> = normalized.chars().collect();
    let mut out = String::with_capacity(normalized.len());
    let mut i = 0;
    while i < chars.len() {
        if let Some(next) = skip_comment(&chars, i) {
            out.push(' ');
            i = next;
        } else if let Some(next) = skip_quote_token(&chars, i) {
            out.push(' ');
            i = next;
        } else if let Some(next) = take_word_or_prefixed_literal(&chars, i, &mut out) {
            i = next;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn skip_comment(chars: &[char], i: usize) -> Option<usize> {
    if chars[i] == '/' && chars.get(i + 1) == Some(&'/') {
        let mut j = i + 2;
        while j < chars.len() && chars[j] != '\n' {
            j += 1;
        }
        return Some(j);
    }
    if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
        return Some(skip_block_comment(chars, i));
    }
    None
}

fn skip_block_comment(chars: &[char], mut i: usize) -> usize {
    let mut depth = 0usize;
    while i < chars.len() {
        if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
            depth += 1;
            i += 2;
        } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return i;
            }
        } else {
            i += 1;
        }
    }
    i
}

fn skip_quote_token(chars: &[char], i: usize) -> Option<usize> {
    if chars[i] == '"' {
        return Some(skip_quoted(chars, i + 1, '"'));
    }
    if chars[i] != '\'' {
        return None;
    }
    skip_char_literal(chars, i).or_else(|| skip_lifetime(chars, i))
}

/// The `r#` prefix on a raw identifier takes two characters.
const RAW_IDENT_PREFIX: usize = 2;

fn raw_ident_end(chars: &[char], i: usize) -> Option<usize> {
    if chars.get(i) == Some(&'r')
        && chars.get(i + 1) == Some(&'#')
        && chars
            .get(i + RAW_IDENT_PREFIX)
            .is_some_and(|&c| is_ident_start(c))
    {
        Some(ident_end(chars, i + RAW_IDENT_PREFIX))
    } else {
        None
    }
}

fn skip_lifetime(chars: &[char], i: usize) -> Option<usize> {
    if let Some(end) = raw_ident_end(chars, i + 1) {
        return Some(end);
    }
    if chars.get(i + 1).is_some_and(|&c| is_ident_start(c)) {
        return Some(ident_end(chars, i + 1));
    }
    None
}

fn take_word_or_prefixed_literal(chars: &[char], i: usize, out: &mut String) -> Option<usize> {
    if let Some(end) = raw_ident_end(chars, i) {
        out.push(' ');
        out.extend(&chars[i + RAW_IDENT_PREFIX..end]);
        out.push(' ');
        return Some(end);
    }
    if !is_ident_char(chars[i]) {
        return None;
    }
    let end = ident_end(chars, i);
    if let Some(next) = skip_prefixed_literal(chars, i, end) {
        out.push(' ');
        return Some(next);
    }
    out.extend(&chars[i..end]);
    Some(end)
}

fn skip_prefixed_literal(chars: &[char], start: usize, end: usize) -> Option<usize> {
    match &chars[start..end] {
        ['r'] | ['b', 'r'] | ['c', 'r'] => skip_raw_string_body(chars, end),
        ['b'] if chars.get(end) == Some(&'"') => Some(skip_quoted(chars, end + 1, '"')),
        ['b'] if chars.get(end) == Some(&'\'') => skip_char_literal(chars, end),
        ['c'] if chars.get(end) == Some(&'"') => Some(skip_quoted(chars, end + 1, '"')),
        _ => None,
    }
}

fn skip_suffix(chars: &[char], i: usize) -> usize {
    if chars.get(i).is_some_and(|&c| is_ident_start(c)) {
        ident_end(chars, i + 1)
    } else {
        i
    }
}

fn skip_quoted(chars: &[char], mut i: usize, quote: char) -> usize {
    while i < chars.len() {
        if chars[i] == '\\' {
            i = (i + 2).min(chars.len());
        } else if chars[i] == quote {
            return skip_suffix(chars, i + 1);
        } else {
            i += 1;
        }
    }
    i
}

fn skip_raw_string_body(chars: &[char], mut j: usize) -> Option<usize> {
    let mut hashes = 0usize;
    while chars.get(j) == Some(&'#') {
        hashes += 1;
        j += 1;
    }
    if chars.get(j) != Some(&'"') {
        return None;
    }
    j += 1;
    while j < chars.len() {
        if chars[j] == '"'
            && chars.len() - (j + 1) >= hashes
            && chars[j + 1..j + 1 + hashes].iter().all(|&c| c == '#')
        {
            return Some(skip_suffix(chars, j + 1 + hashes));
        }
        j += 1;
    }
    Some(chars.len())
}

fn skip_char_literal(chars: &[char], i: usize) -> Option<usize> {
    if chars[i] != '\'' {
        return None;
    }
    match chars.get(i + 1) {
        Some('\\') => Some(skip_quoted(chars, i + 1, '\'')),
        Some(&c) if c != '\'' && c != '\n' && chars.get(i + 2) == Some(&'\'') => {
            Some(skip_suffix(chars, i + 3))
        }
        _ => None,
    }
}
