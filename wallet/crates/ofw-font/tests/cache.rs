//! These tests check that the glyph cache draws each glyph once per face and size, and places
//! each mask on the baseline. They also check that no source file uses an OS-seeded hash map.

use std::path::{Path, PathBuf};

use ofw_font::{Font, GlyphCache, Mask, REGULAR, SEMIBOLD};

const BODY: f32 = 13.0;
const SEEDED_HASHERS: [&str; 4] = ["HashMap", "HashSet", "RandomState", "DefaultHasher"];

fn ink(mask: &Mask) -> u32 {
    mask.alpha.iter().map(|&alpha| u32::from(alpha)).sum()
}

#[test]
fn a_mask_is_drawn_once_per_face_and_size() {
    let (regular, semibold) = (
        Font::parse(REGULAR).unwrap(),
        Font::parse(SEMIBOLD).unwrap(),
    );
    let h = regular.glyph('H');
    let mut cache = GlyphCache::new();
    let first: *const Mask = cache.mask(&regular, h, BODY);
    let again: *const Mask = cache.mask(&regular, h, BODY);
    assert_eq!(first, again, "the second call draws the glyph again");
    let light = ink(cache.mask(&regular, h, BODY));
    let heavy = ink(cache.mask(&semibold, semibold.glyph('H'), BODY));
    assert!(
        heavy > light,
        "SemiBold drew {heavy} of ink and Regular {light}"
    );
    let retina = cache.mask(&regular, h, 2.0 * BODY);
    assert!(
        ink(retina) > 3 * light,
        "the 2x mask has {} of ink",
        ink(retina)
    );
}

#[test]
fn a_mask_sits_on_the_baseline() {
    let font = Font::parse(REGULAR).unwrap();
    let mut cache = GlyphCache::new();
    let h = cache.glyph(&font, font.glyph('H'), BODY);
    let bottom = h.top + h.mask.height as i32;
    assert!(
        h.top < -8 && h.top > -11,
        "H starts {} px above the baseline",
        -h.top
    );
    assert!(
        bottom == 0 || bottom == 1,
        "H ends {bottom} px below the baseline"
    );
    let p = cache.glyph(&font, font.glyph('p'), BODY);
    assert!(
        p.top + p.mask.height as i32 > 2,
        "the descender of p stays above the baseline"
    );
}

#[test]
fn a_space_and_a_bad_size_draw_nothing() {
    let font = Font::parse(REGULAR).unwrap();
    let mut cache = GlyphCache::new();
    assert!(cache.mask(&font, font.glyph(' '), BODY).alpha.is_empty());
    for px in [0.0, -BODY, f32::NAN, f32::INFINITY, 1e9] {
        let mask = cache.mask(&font, font.glyph('H'), px);
        assert!(mask.alpha.is_empty(), "{px} px drew a mask");
    }
}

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

fn names(code: &str, name: &str) -> bool {
    let lines = code
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"));
    let mut words = lines.flat_map(|line| line.split(|c: char| !(c.is_alphanumeric() || c == '_')));
    words.any(|word| word == name)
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
        for banned in SEEDED_HASHERS {
            assert!(!names(&source, banned), "{} names {banned}", path.display());
        }
    }
}
