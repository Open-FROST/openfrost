//! These tests draw into a borrowed surface and check the pixels against a canvas in both
//! formats and with odd strides. They also check what a surface refuses.

#![forbid(unsafe_code)]

mod common;

use common::circle;
use ofw_raster::{
    draw_mask, fill_path, fill_rect, fill_rounded_rect, stroke_rect, Canvas, Color, Mask,
    PixelFormat, PixelLayout, Rect, Surface, SurfaceError, Target, MAX_PIXELS, MAX_SIDE,
};

const WIDTH: u32 = 13;
const HEIGHT: u32 = 9;
/// Each pixel takes four bytes, one for each channel.
const BYTES_PER_PIXEL: usize = 4;
/// Padding bytes start as this value, so a test sees any write past a row's pixels.
const PADDING: u8 = 0xA5;
const FORMATS: [PixelFormat; 2] = [PixelFormat::Rgba8888, PixelFormat::Bgra8888];
/// These colours have a different value in every channel, so a swapped channel shows.
const INK: Color = Color {
    r: 0x10,
    g: 0x2F,
    b: 0x3B,
    a: 200,
};
const PAPER: Color = Color {
    r: 0xF4,
    g: 0xE1,
    b: 0xC8,
    a: 255,
};

/// `Clipped` lets one scene push and pop clips on a canvas and on a surface.
trait Clipped: Target {
    fn push(&mut self, rect: Rect);
    fn pop(&mut self);
}

impl Clipped for Canvas {
    fn push(&mut self, rect: Rect) {
        self.push_clip(rect);
    }

    fn pop(&mut self) {
        self.pop_clip();
    }
}

impl Clipped for Surface<'_> {
    fn push(&mut self, rect: Rect) {
        self.push_clip(rect);
    }

    fn pop(&mut self) {
        self.pop_clip();
    }
}

/// `scene` draws with every drawing call, inside and outside a clip.
fn scene(target: &mut impl Clipped) {
    fill_rect(target, Rect::new(0.5, 0.25, 6.3, 4.6), INK);
    stroke_rect(target, Rect::new(2.2, 1.7, 9.4, 6.1), 1.5, PAPER);
    target.push(Rect::new(2.0, 1.0, 8.0, 6.0));
    fill_path(target, &circle(9.0, 5.0, 3.3), Color::hex(0x7A1F5C));
    fill_rounded_rect(target, Rect::new(1.5, 0.5, 9.0, 7.0), 2.5, INK);
    target.pop();
    let mask = Mask {
        width: 3,
        height: 2,
        alpha: vec![0, 64, 128, 192, 255, 32],
    };
    draw_mask(target, &mask, 10, 7, INK);
}

fn layout(stride: u32, format: PixelFormat) -> PixelLayout {
    PixelLayout {
        width: WIDTH,
        height: HEIGHT,
        stride,
        format,
    }
}

/// `strides` gives a tight stride and strides with 1, 3 and 7 bytes of padding.
fn strides() -> impl Iterator<Item = u32> {
    [0, 1, 3, 7].into_iter().map(|padding| WIDTH * 4 + padding)
}

/// `decode` reads one pixel's bytes as `0xAARRGGBB`.
fn decode(format: PixelFormat, bytes: &[u8]) -> u32 {
    let [b0, b1, b2, b3] = [bytes[0], bytes[1], bytes[2], bytes[3]];
    match format {
        PixelFormat::Rgba8888 => u32::from_be_bytes([b3, b0, b1, b2]),
        PixelFormat::Bgra8888 => u32::from_be_bytes([b3, b2, b1, b0]),
    }
}

/// `assert_matches` checks every pixel of `bytes` against `canvas`, and every padding byte
/// against [`PADDING`].
fn assert_matches(bytes: &[u8], layout: PixelLayout, canvas: &Canvas) {
    let row = WIDTH as usize * 4;
    for (y, line) in (0..).zip(bytes.chunks(layout.stride as usize)) {
        for (x, pixel) in (0..).zip(line[..row].chunks(4)) {
            let actual = decode(layout.format, pixel);
            assert_eq!(actual, canvas.pixel(x, y), "pixel ({x}, {y}) in {layout:?}");
        }
        assert!(
            line[row..].iter().all(|&byte| byte == PADDING),
            "row {y} lost its padding in {layout:?}"
        );
    }
}

#[test]
fn a_surface_draws_what_a_canvas_draws_in_both_formats_and_odd_strides() {
    for format in FORMATS {
        for stride in strides() {
            let layout = layout(stride, format);
            let mut bytes = vec![PADDING; (stride * HEIGHT) as usize];
            let mut canvas = Canvas::new(WIDTH, HEIGHT).unwrap();
            let mut surface = Surface::new(&mut bytes, layout).unwrap();
            canvas.clear(PAPER);
            surface.clear(PAPER);
            scene(&mut canvas);
            scene(&mut surface);
            assert_matches(&bytes, layout, &canvas);
        }
    }
}

#[test]
fn a_surface_blends_over_the_pixels_the_caller_gave() {
    let canvas_pixel = Color {
        r: 32,
        g: 64,
        b: 96,
        a: 128,
    };
    let mut canvas = Canvas::new(WIDTH, HEIGHT).unwrap();
    canvas.clear(canvas_pixel);
    assert_eq!(canvas.pixel(0, 0), 0x8010_2030);
    let given: [(PixelFormat, [u8; 4]); 2] = [
        (PixelFormat::Rgba8888, [0x10, 0x20, 0x30, 0x80]),
        (PixelFormat::Bgra8888, [0x30, 0x20, 0x10, 0x80]),
    ];
    scene(&mut canvas);
    for (format, pixel) in given {
        for stride in strides() {
            let layout = layout(stride, format);
            let mut bytes = vec![PADDING; (stride * HEIGHT) as usize];
            for line in bytes.chunks_mut(stride as usize) {
                for slot in line[..WIDTH as usize * 4].chunks_mut(4) {
                    slot.copy_from_slice(&pixel);
                }
            }
            scene(&mut Surface::new(&mut bytes, layout).unwrap());
            assert_matches(&bytes, layout, &canvas);
        }
    }
}

#[test]
fn each_format_puts_the_channels_in_memory_order() {
    let mut rgba = [0; 4];
    let mut bgra = [0; 4];
    let one = |format| PixelLayout {
        width: 1,
        height: 1,
        stride: 4,
        format,
    };
    let navy = Color::hex(0x102F3B);
    Surface::new(&mut rgba, one(PixelFormat::Rgba8888))
        .unwrap()
        .clear(navy);
    Surface::new(&mut bgra, one(PixelFormat::Bgra8888))
        .unwrap()
        .clear(navy);
    assert_eq!(rgba, [0x10, 0x2F, 0x3B, 0xFF]);
    assert_eq!(bgra, [0x3B, 0x2F, 0x10, 0xFF]);
}

#[test]
fn wipe_zeroes_every_byte_with_the_padding() {
    for format in FORMATS {
        for stride in strides() {
            let mut bytes = vec![PADDING; (stride * HEIGHT) as usize];
            let mut surface = Surface::new(&mut bytes, layout(stride, format)).unwrap();
            surface.clear(PAPER);
            scene(&mut surface);
            surface.wipe();
            assert!(bytes.iter().all(|&byte| byte == 0), "stride {stride}");
        }
    }
}

#[test]
fn a_bad_size_is_refused() {
    let sizes = [
        (0, 1),
        (1, 0),
        (MAX_SIDE + 1, 1),
        (1, MAX_SIDE + 1),
        (MAX_SIDE, (MAX_PIXELS / MAX_SIDE as usize) as u32 + 1),
    ];
    for (width, height) in sizes {
        let layout = PixelLayout {
            width,
            height,
            stride: width.saturating_mul(4),
            format: PixelFormat::Rgba8888,
        };
        let refused = Surface::new(&mut [0; 16], layout).map(|_| ());
        assert_eq!(refused, Err(SurfaceError::Size), "{width} × {height}");
    }
}

#[test]
fn a_stride_shorter_than_a_row_is_refused() {
    let layout = layout(WIDTH * 4 - 1, PixelFormat::Rgba8888);
    let mut bytes = vec![0; (layout.stride * HEIGHT) as usize];
    let refused = Surface::new(&mut bytes, layout).map(|_| ());
    assert_eq!(refused, Err(SurfaceError::Stride));
}

#[test]
fn a_buffer_of_the_wrong_length_is_refused() {
    let stride = WIDTH * 4 + 3;
    let exact = (stride * HEIGHT) as usize;
    for len in [0, exact - 1, exact + 1, exact - 3] {
        let mut bytes = vec![0; len];
        let refused = Surface::new(&mut bytes, layout(stride, PixelFormat::Bgra8888)).map(|_| ());
        assert_eq!(refused, Err(SurfaceError::Length), "{len} bytes");
    }
}

#[test]
fn debug_shows_the_layout_and_never_the_pixels() {
    let layout = layout(WIDTH * 4 + 1, PixelFormat::Rgba8888);
    let mut bytes = vec![PADDING; (layout.stride * HEIGHT) as usize];
    let mut surface = Surface::new(&mut bytes, layout).unwrap();
    surface.push_clip(Rect::new(1.0, 1.0, 2.0, 2.0));
    assert_eq!(
        format!("{surface:?}"),
        "Surface { layout: PixelLayout { width: 13, height: 9, stride: 53, format: Rgba8888 }, \
         clips: 1, .. }"
    );
}

#[test]
fn layout_returns_the_given_layout() {
    for format in FORMATS {
        for stride in strides() {
            let expected = layout(stride, format);
            let mut bytes = vec![0; (stride * HEIGHT) as usize];
            let surface = Surface::new(&mut bytes, expected).unwrap();
            assert_eq!(surface.layout(), expected);
        }
    }
}

#[test]
fn clear_ignores_the_clip_overwrites_with_transparent_and_keeps_padding() {
    let row = WIDTH as usize * 4;
    for format in FORMATS {
        let stride = WIDTH * 4 + 3;
        let mut bytes = vec![PADDING; (stride * HEIGHT) as usize];
        let mut surface = Surface::new(&mut bytes, layout(stride, format)).unwrap();
        surface.clear(PAPER);
        surface.push_clip(Rect::new(2.0, 2.0, 3.0, 3.0));
        surface.clear(Color::TRANSPARENT);
        for (y, line) in bytes.chunks(stride as usize).enumerate() {
            assert!(
                line[..row].iter().all(|&byte| byte == 0),
                "row {y} kept nonzero pixel bytes in {format:?}"
            );
            assert!(
                line[row..].iter().all(|&byte| byte == PADDING),
                "row {y} lost padding in {format:?}"
            );
        }
    }
}

#[test]
fn wipe_ignores_the_clip_and_zeroes_padding() {
    for format in FORMATS {
        let stride = WIDTH * 4 + 3;
        let mut bytes = vec![PADDING; (stride * HEIGHT) as usize];
        let mut surface = Surface::new(&mut bytes, layout(stride, format)).unwrap();
        surface.clear(PAPER);
        surface.push_clip(Rect::new(2.0, 2.0, 3.0, 3.0));
        surface.wipe();
        assert!(bytes.iter().all(|&byte| byte == 0), "{format:?}");
    }
}

#[test]
fn a_bad_size_with_a_short_stride_gives_size_first() {
    let cases = [
        (1, 0),
        (u32::MAX, 1),
        (MAX_SIDE + 1, 1),
        (1, MAX_SIDE + 1),
        (MAX_SIDE, (MAX_PIXELS / MAX_SIDE as usize) as u32 + 1),
    ];
    for (width, height) in cases {
        let layout = PixelLayout {
            width,
            height,
            stride: 0,
            format: PixelFormat::Rgba8888,
        };
        let mut bytes = [0u8; BYTES_PER_PIXEL];
        let refused = Surface::new(&mut bytes, layout).map(|_| ());
        assert_eq!(refused, Err(SurfaceError::Size), "{width} × {height}");
    }
}

#[test]
fn the_largest_accepted_sizes_build_a_surface() {
    let max_other = (MAX_PIXELS / MAX_SIDE as usize) as u32;
    let cases = [
        (MAX_SIDE, 1),
        (1, MAX_SIDE),
        (MAX_SIDE, max_other),
        (max_other, MAX_SIDE),
    ];
    let mut bytes = vec![0u8; MAX_PIXELS * BYTES_PER_PIXEL];
    for (width, height) in cases {
        let stride = width * BYTES_PER_PIXEL as u32;
        let len = stride as usize * height as usize;
        let expected = PixelLayout {
            width,
            height,
            stride,
            format: PixelFormat::Rgba8888,
        };
        let surface = Surface::new(&mut bytes[..len], expected).unwrap();
        assert_eq!(surface.layout(), expected);
    }
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "pop_clip without a push_clip")]
fn pop_clip_without_push_clip_panics_in_debug_builds() {
    let mut bytes = [0u8; BYTES_PER_PIXEL];
    let one = PixelLayout {
        width: 1,
        height: 1,
        stride: BYTES_PER_PIXEL as u32,
        format: PixelFormat::Rgba8888,
    };
    Surface::new(&mut bytes, one).unwrap().pop_clip();
}

#[cfg(not(debug_assertions))]
#[test]
fn pop_clip_without_push_clip_keeps_the_whole_surface_in_release_builds() {
    let stride = WIDTH * BYTES_PER_PIXEL as u32;
    let mut bytes = vec![0u8; (stride * HEIGHT) as usize];
    let mut surface = Surface::new(&mut bytes, layout(stride, PixelFormat::Rgba8888)).unwrap();
    surface.pop_clip();
    fill_rect(
        &mut surface,
        Rect::new(0.0, 0.0, WIDTH as f32, HEIGHT as f32),
        PAPER,
    );
    let expected = [PAPER.r, PAPER.g, PAPER.b, PAPER.a];
    assert!(bytes
        .chunks_exact(BYTES_PER_PIXEL)
        .all(|pixel| pixel == expected));
}

#[test]
fn a_short_stride_with_a_wrong_length_gives_stride_first() {
    let short = layout(WIDTH * 4 - 1, PixelFormat::Rgba8888);
    let mut wrong_len = [0u8; 1];
    let refused = Surface::new(&mut wrong_len, short).map(|_| ());
    assert_eq!(refused, Err(SurfaceError::Stride));
}

#[test]
fn a_stride_times_height_that_overflows_u32_gives_length_without_panicking() {
    // Multiplying 4 by (1 << 30) + 1 wraps to 4 in u32, matching the buffer length. Surface::new
    // multiplies in usize, so only a 32-bit target exercises the checked-product overflow.
    let cases = [(1, 4, (1_u32 << 30) + 1), (1, 2, u32::MAX)];
    for (width, height, stride) in cases {
        let layout = PixelLayout {
            width,
            height,
            stride,
            format: PixelFormat::Rgba8888,
        };
        let mut bytes = [0u8; 4];
        let refused = Surface::new(&mut bytes, layout).map(|_| ());
        assert_eq!(
            refused,
            Err(SurfaceError::Length),
            "{width} × {height} stride {stride}"
        );
    }
}

#[test]
fn surface_errors_explain_themselves_without_leaking_input() {
    let bad_size = Surface::new(
        &mut [0u8; 4],
        PixelLayout {
            width: 0,
            height: 77,
            stride: 4,
            format: PixelFormat::Rgba8888,
        },
    )
    .unwrap_err()
    .to_string();
    assert_eq!(bad_size, "the surface's size is outside the raster limits");
    assert!(!bad_size.contains("77"));

    let bad_stride = Surface::new(&mut [0u8; 8], layout(19, PixelFormat::Rgba8888))
        .unwrap_err()
        .to_string();
    assert_eq!(
        bad_stride,
        "the surface's stride is shorter than a row of pixels"
    );
    assert!(!bad_stride.contains("19"));

    let bad_len = Surface::new(&mut [0xA5; 17], layout(WIDTH * 4, PixelFormat::Rgba8888))
        .unwrap_err()
        .to_string();
    assert_eq!(bad_len, "the surface's bytes don't fill its rows exactly");
    assert!(!bad_len.contains("17"));
}
