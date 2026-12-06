//! These tests scan the source files for identifiers that allocate unwiped buffers, build masks
//! on the secret path, or seed hashers from operating-system randomness.

#![forbid(unsafe_code)]

mod lexer;

use std::path::{Path, PathBuf};

use lexer::names;

const SEEDED_HASHERS: [&str; 4] = ["HashMap", "HashSet", "RandomState", "DefaultHasher"];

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

fn rust_sources(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_sources(&path, files);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            files.push(path);
        }
    }
}

/// `secret_sources` gives `src/secret.rs` and every file under `src/secret/` but the unit tests.
fn secret_sources() -> Vec<PathBuf> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let tests = src.join("secret").join("tests.rs");
    let mut files = vec![src.join("secret.rs")];
    let mut under = Vec::new();
    rust_sources(&src.join("secret"), &mut under);
    assert!(under.contains(&tests), "src/secret/tests.rs was not found");
    files.extend(under.into_iter().filter(|path| path != &tests));
    files
}

/// `scanned_source` reads `path` and checks that the lexer can scan the file.
fn scanned_source(path: &Path) -> String {
    let source = std::fs::read_to_string(path).unwrap();
    assert!(
        is_scannable_source(&source),
        "{} must hold ASCII bytes only and omit a leading #! prefix",
        path.display()
    );
    source
}

/// `is_scannable_source` checks that `source` holds ASCII bytes only and omits a leading `#!`
/// prefix.
fn is_scannable_source(source: &str) -> bool {
    source.is_ascii() && !source.starts_with("#!")
}

#[test]
fn a_scanned_source_is_ascii_without_a_shebang() {
    assert!(is_scannable_source("let a = 1;\n"));
    assert!(!is_scannable_source("let a = 1; // 1024 \u{00D7} 5\n"));
    assert!(!is_scannable_source("return\u{200E}Vec::new();\n"));
    assert!(!is_scannable_source("\u{FEFF}let a = 1;\n"));
    assert!(!is_scannable_source("#!/usr/bin/env rust\nlet a = 1;\n"));
    assert!(!is_scannable_source("#![allow(dead_code)]\nlet a = 1;\n"));
}

/// The secret path must never reach the plain path's text helpers or unwiped containers. The scan
/// checks direct names only, so a review still has to catch an indirect copy.
#[test]
fn the_secret_path_never_names_a_string_helper() {
    for path in secret_sources() {
        let source = scanned_source(&path);
        for name in UNWIPED {
            assert!(!names(&source, name), "{} names {name}", path.display());
        }
    }
}

/// The secret path gets its masks only from `draw_printable_ascii`, which takes a font and a size
/// and no text. The scan checks direct names only, so a review still has to catch an indirect
/// copy.
#[test]
fn the_secret_path_never_builds_a_mask_from_its_text() {
    let mut draws_alphabet = false;
    for path in secret_sources() {
        let source = scanned_source(&path);
        for name in MASK_MAKERS {
            assert!(!names(&source, name), "{} names {name}", path.display());
        }
        draws_alphabet |= names(&source, "draw_printable_ascii");
    }
    assert!(draws_alphabet);
}

/// rustc drops one leading byte order mark before it looks for a shebang line.
const BYTE_ORDER_MARK: char = '\u{FEFF}';

/// `has_shebang` says whether `source` starts with a shebang line, which rustc skips. Only `#![`
/// passes, so a rare attribute spelling such as `#! /* c */ [` fails closed.
fn has_shebang(source: &str) -> bool {
    source.starts_with("#!") && !source.starts_with("#![")
}

/// `names_a_seeded_hasher` says whether `source` names an OS-seeded hasher. A shebang line could
/// hide a name from the lexer, so a file with one counts as naming a hasher.
fn names_a_seeded_hasher(source: &str) -> bool {
    let source = source.strip_prefix(BYTE_ORDER_MARK).unwrap_or(source);
    has_shebang(source) || SEEDED_HASHERS.iter().any(|banned| names(source, banned))
}

#[test]
fn the_crate_never_names_an_os_seeded_hasher() {
    let mut files = Vec::new();
    rust_sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    assert!(!files.is_empty());
    for path in files {
        let source = std::fs::read_to_string(&path).unwrap();
        assert!(
            !names_a_seeded_hasher(&source),
            "{} names an OS-seeded hasher or starts with a shebang",
            path.display()
        );
    }
}

#[test]
fn a_shebang_cannot_hide_a_seeded_hasher() {
    let hidden = "#! \"\nuse std::collections::HashMap;\n// \"\n";
    assert!(!names(hidden, "HashMap"), "the lexer must miss the name");
    assert!(names_a_seeded_hasher(hidden));
    assert!(names_a_seeded_hasher(&format!("{BYTE_ORDER_MARK}{hidden}")));
    assert!(names_a_seeded_hasher("#!/usr/bin/env rust\nfn f() {}\n"));
    assert!(names_a_seeded_hasher("use std::collections::HashMap;\n"));
}

/// The lexer reads a byte order mark as part of the word after it. An `include!`d expression
/// file can start with a mark and then a name.
#[test]
fn a_byte_order_mark_cannot_hide_a_seeded_hasher() {
    let marked = format!("{BYTE_ORDER_MARK}HashMap::<u8, u8>::new()\n");
    assert!(!names(&marked, "HashMap"), "the lexer must miss the name");
    assert!(names_a_seeded_hasher(&marked));
}

#[test]
fn an_inner_attribute_or_a_comment_passes_the_hasher_scan() {
    let attribute = "#![forbid(unsafe_code)]\nfn f() {}\n";
    assert!(!names_a_seeded_hasher(attribute));
    assert!(!names_a_seeded_hasher(&format!(
        "{BYTE_ORDER_MARK}{attribute}"
    )));
    assert!(!names_a_seeded_hasher("// HashMap\nfn f() {}\n"));
}
