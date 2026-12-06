//! These cases check that the lexer finds names in code and skips comments, lifetimes and
//! literals the way rustc does.

use super::names;

/// Each pair holds Rust source that exposes the named identifier outside comments and literals.
const FOUND_IN_CODE: &[(&str, &str)] = &[
    ("wrap (x)", "wrap"),
    ("#[cfg(test)]\nmod tests;\nlet v = Vec::<u8>::new();", "Vec"),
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
