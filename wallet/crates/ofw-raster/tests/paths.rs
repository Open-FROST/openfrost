//! These tests fill paths and check the coverage of each pixel against the exact geometry.

#![forbid(unsafe_code)]

mod common;

use common::{alpha, assert_alpha, circle, covered, polygon, shoelace, NAVY, OPAQUE_NAVY};
use ofw_raster::{draw_mask, fill_path, Canvas, Mask, Path, Rect};

/// `alphas` fills `path` into a new canvas and gives every pixel's alpha, row by row.
fn alphas(path: &Path, width: u32, height: u32) -> Vec<u8> {
    let mut canvas = Canvas::new(width, height).unwrap();
    fill_path(&mut canvas, path, NAVY);
    canvas.pixels().iter().map(|&pixel| alpha(pixel)).collect()
}

fn assert_near(actual: &[u8], expected: &[u8]) {
    let near = actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, e)| a.abs_diff(*e) <= 1);
    assert!(near, "alphas {actual:?}, not {expected:?}");
}

#[test]
fn a_half_pixel_edge_gives_half_alpha() {
    let square = [(0.5, 0.0), (2.5, 0.0), (2.5, 1.0), (0.5, 1.0)];
    assert_near(&alphas(&polygon(&square), 3, 1), &[128, 255, 128]);
}

#[test]
fn a_triangle_covers_its_area() {
    let triangle = [(10.3, 5.7), (90.1, 30.2), (40.6, 95.9)];
    let mut canvas = Canvas::new(100, 100).unwrap();
    fill_path(&mut canvas, &polygon(&triangle), NAVY);
    let area = shoelace(&triangle);
    let drawn = covered(&canvas);
    assert!(
        (drawn - area).abs() <= area * 0.01,
        "covered {drawn} of {area}"
    );
}

/// The diagonal of this triangle halves each pixel it crosses, and every pixel above the
/// diagonal is whole.
#[test]
fn a_slanted_edge_covers_each_pixel_by_its_share() {
    let triangle = polygon(&[(0.0, 0.0), (6.0, 0.0), (6.0, 6.0)]);
    let shares = |x: u32, y: u32| match x.cmp(&y) {
        std::cmp::Ordering::Less => 0,
        std::cmp::Ordering::Equal => 128,
        std::cmp::Ordering::Greater => 255,
    };
    let expected: Vec<u8> = (0..36).map(|i| shares(i % 6, i / 6)).collect();
    assert_near(&alphas(&triangle, 6, 6), &expected);
    let square = polygon(&[(0.5, 0.5), (1.5, 0.5), (1.5, 1.5), (0.5, 1.5)]);
    assert_near(&alphas(&square, 2, 2), &[64, 64, 64, 64]);
}

#[test]
fn quadratic_curves_follow_the_circle() {
    let mut canvas = Canvas::new(50, 50).unwrap();
    fill_path(&mut canvas, &circle(25.0, 25.0, 20.0), NAVY);
    // Flattening at 0.25 pixels cuts at most 2/3 × 0.25 pixels of area per pixel of the
    // circumference, which is 1.7% of this circle.
    let area = std::f32::consts::PI * 20.0 * 20.0;
    let drawn = covered(&canvas);
    assert!(
        (drawn - area).abs() <= area * 0.02,
        "covered {drawn} of {area}"
    );
    assert_eq!(canvas.pixel(25, 25), OPAQUE_NAVY);
    assert_eq!(canvas.pixel(25, 2), 0);
}

#[test]
fn overlapping_contours_fill_by_the_nonzero_rule() {
    let outer = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
    let contour = |path: &mut Path, points: &[(f32, f32)]| {
        path.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            path.line_to(x, y);
        }
    };
    let mut both = polygon(&outer);
    contour(&mut both, &[(2.0, 2.0), (8.0, 2.0), (8.0, 8.0), (2.0, 8.0)]);
    let mut hole = polygon(&outer);
    contour(&mut hole, &[(2.0, 2.0), (2.0, 8.0), (8.0, 8.0), (8.0, 2.0)]);
    let mut canvas = Canvas::new(10, 10).unwrap();
    fill_path(&mut canvas, &both, NAVY);
    assert_eq!(canvas.pixel(5, 5), OPAQUE_NAVY);
    let mut canvas = Canvas::new(10, 10).unwrap();
    fill_path(&mut canvas, &hole, NAVY);
    assert_eq!(canvas.pixel(5, 5), 0);
    assert_eq!(canvas.pixel(1, 5), OPAQUE_NAVY);
    assert!((covered(&canvas) - 64.0).abs() < 0.5);
}

#[test]
fn a_mask_from_a_path_draws_like_the_path() {
    let triangle = [(1.2, 0.4), (14.8, 6.1), (5.5, 11.9)];
    let shape = polygon(&triangle).map(|x, y| (x * 2.0, y * 2.0));
    let mut direct = Canvas::new(32, 32).unwrap();
    fill_path(&mut direct, &shape, NAVY);
    let mut masked = Canvas::new(32, 32).unwrap();
    draw_mask(
        &mut masked,
        &Mask::from_path(&shape, 32, 32).unwrap(),
        0,
        0,
        NAVY,
    );
    for y in 0..32 {
        for x in 0..32 {
            assert_alpha(&masked, x, y, alpha(direct.pixel(x, y)));
        }
    }
    let area = shoelace(&triangle) * 4.0;
    assert!((covered(&direct) - area).abs() <= area * 0.01);
}

#[test]
fn bounds_hold_every_point_and_refuse_bad_ones() {
    assert_eq!(Path::new().bounds(), None);
    let mut curve = Path::new();
    curve.move_to(1.0, 1.0).quad_to(5.0, -3.0, 2.0, 4.0);
    assert_eq!(curve.bounds(), Some(Rect::new(1.0, -3.0, 4.0, 7.0)));
    let mut from_origin = Path::new();
    from_origin.line_to(3.0, 2.0);
    assert_eq!(from_origin.bounds(), Some(Rect::new(0.0, 0.0, 3.0, 2.0)));
    let mut bad = Path::new();
    bad.move_to(0.0, 0.0).line_to(f32::NAN, 1.0);
    assert_eq!(bad.bounds(), None);
}

/// The diagonal of this triangle runs from 10^8 pixels away, where an `f32` can't hold the
/// difference between a far corner and a pixel's edge.
#[test]
fn a_far_diagonal_keeps_its_slope() {
    let r = 1e8;
    let below_diagonal = polygon(&[(-r, -r), (r, r), (-r, r)]);
    let shares = |i: u32| match (i % 4).cmp(&(i / 4)) {
        std::cmp::Ordering::Less => 255,
        std::cmp::Ordering::Equal => 128,
        std::cmp::Ordering::Greater => 0,
    };
    let expected: Vec<u8> = (0..16).map(shares).collect();
    assert_near(&alphas(&below_diagonal, 4, 4), &expected);
}

/// The height of this needle, from `-f32::MAX` to `f32::MAX`, overflows an `f32`.
#[test]
fn a_needle_from_the_largest_f32_keeps_its_width() {
    let m = f32::MAX;
    let needle = polygon(&[(-1.0, -m), (1.0, -m), (0.0, m)]);
    assert_near(&alphas(&needle, 1, 1), &[128]);
}

#[test]
fn an_edge_far_left_adds_its_whole_winding() {
    let far_left = polygon(&[
        (-8_388_608.0, 0.0),
        (-8_388_607.0, 1.0),
        (1.0, 1.0),
        (1.0, 0.0),
    ]);
    assert_near(&alphas(&far_left, 2, 1), &[255, 0]);
    assert_near(&Mask::from_path(&far_left, 2, 1).unwrap().alpha, &[255, 0]);
}

/// The path's width, 10^8 + 1, rounds to 10^8 in an `f32`, so `x + w` misses the right edge.
#[test]
fn a_path_far_left_still_reaches_its_right_edge() {
    let wide = polygon(&[(-1e8, 0.0), (1.0, 0.0), (1.0, 1.0), (-1e8, 1.0)]);
    assert_near(&alphas(&wide, 1, 1), &[255]);
}

#[test]
fn hostile_paths_never_panic() {
    let nan = f32::NAN;
    let broken = polygon(&[(nan, 0.0), (4.0, 0.0), (0.0, 4.0)]);
    assert_eq!(alphas(&broken, 4, 4), [0; 16]);

    // This shape's edges lie 10^30 pixels away, and its inside covers the whole canvas.
    let mut far = Path::new();
    far.move_to(-1e30, -1e30);
    far.quad_to(1e30, -1e30, 1e30, 1e30);
    far.line_to(-1e30, 1e30);
    assert_eq!(alphas(&far, 4, 4), [255; 16]);
    assert!(Canvas::new(0, 0).is_none());
    assert!(Mask::from_path(&far, 0, 0).is_none());
}
