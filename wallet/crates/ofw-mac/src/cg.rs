//! This module blits an [`ofw_ui::Canvas`] into a macOS CoreGraphics context.

use std::ffi::c_void;

use ofw_ui::Canvas;

use crate::objc::{catch_panic, NSRect};

/// `CGContextRef` is an opaque CoreGraphics drawing context pointer.
pub type CGContextRef = *mut c_void;
type CGColorSpaceRef = *mut c_void;
type CGDataProviderRef = *mut c_void;
type CGImageRef = *mut c_void;
type CFStringRef = *const c_void;

type CGColorRenderingIntent = i32;
type CGInterpolationQuality = i32;

const BITS_PER_COMPONENT: usize = 8;
const BITS_PER_PIXEL: usize = 32;
const BYTES_PER_PIXEL: usize = 4;
const RENDERING_INTENT_DEFAULT: CGColorRenderingIntent = 0;
const INTERPOLATION_NONE: CGInterpolationQuality = 1;

/// `Canvas` packs premultiplied RGBA8 as host-endian `0xAARRGGBB`, which matches
/// `kCGImageAlphaPremultipliedFirst | kCGImageByteOrder32Host`.
const ALPHA_PREMULTIPLIED_FIRST: u32 = 2;
#[cfg(target_endian = "little")]
const BYTE_ORDER_32_HOST: u32 = 2 << 12;
#[cfg(target_endian = "big")]
const BYTE_ORDER_32_HOST: u32 = 4 << 12;
const CANVAS_BITMAP_INFO: u32 = ALPHA_PREMULTIPLIED_FIRST | BYTE_ORDER_32_HOST;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    static kCGColorSpaceSRGB: CFStringRef;
    fn CGColorSpaceCreateWithName(name: CFStringRef) -> CGColorSpaceRef;
    fn CGColorSpaceCreateDeviceRGB() -> CGColorSpaceRef;
    fn CGColorSpaceRelease(space: CGColorSpaceRef);
    fn CGDataProviderCreateWithData(
        info: *mut c_void,
        data: *const c_void,
        size: usize,
        release_data: Option<extern "C" fn(*mut c_void, *const c_void, usize)>,
    ) -> CGDataProviderRef;
    fn CGDataProviderRelease(provider: CGDataProviderRef);
    fn CGImageCreate(
        width: usize,
        height: usize,
        bits_per_component: usize,
        bits_per_pixel: usize,
        bytes_per_row: usize,
        space: CGColorSpaceRef,
        bitmap_info: u32,
        provider: CGDataProviderRef,
        decode: *const f64,
        should_interpolate: bool,
        intent: CGColorRenderingIntent,
    ) -> CGImageRef;
    fn CGImageRelease(image: CGImageRef);
    fn CGContextSaveGState(ctx: CGContextRef);
    fn CGContextRestoreGState(ctx: CGContextRef);
    fn CGContextTranslateCTM(ctx: CGContextRef, tx: f64, ty: f64);
    fn CGContextScaleCTM(ctx: CGContextRef, sx: f64, sy: f64);
    fn CGContextSetInterpolationQuality(ctx: CGContextRef, quality: CGInterpolationQuality);
    fn CGContextDrawImage(ctx: CGContextRef, rect: NSRect, image: CGImageRef);
}

/// `PixelFrame` owns a detached copy of a [`Canvas`] pixel buffer ready for CoreGraphics.
pub struct PixelFrame {
    width: usize,
    height: usize,
    pixels: Vec<u32>,
}

impl PixelFrame {
    /// `from_canvas` snapshots `canvas` so drawing holds no borrow on `App`.
    pub fn from_canvas(canvas: &Canvas) -> PixelFrame {
        PixelFrame {
            width: canvas.width() as usize,
            height: canvas.height() as usize,
            pixels: canvas.pixels().to_vec(),
        }
    }
}

/// `blit_frame` draws `frame` upright into a flipped `NSView` CoreGraphics context covering `bounds`.
///
/// # Safety
///
/// `ctx` must be a valid `CGContextRef` whose transform matches a flipped `NSView` (`isFlipped == YES`).
pub unsafe fn blit_frame(ctx: CGContextRef, bounds: NSRect, frame: PixelFrame) -> bool {
    if ctx.is_null() || frame.width == 0 || frame.height == 0 {
        return false;
    }
    let image = make_cg_image(frame);
    if image.is_null() {
        return false;
    }
    let dest = NSRect::new(0.0, 0.0, bounds.size.width, bounds.size.height);
    // SAFETY: `ctx` is valid by caller contract and `image` is a non-null `CGImageRef`.
    // Flipping locally cancels the `isFlipped` CTM so row 0 of `Canvas` draws at the top edge.
    unsafe {
        CGContextSaveGState(ctx);
        CGContextSetInterpolationQuality(ctx, INTERPOLATION_NONE);
        CGContextTranslateCTM(ctx, 0.0, bounds.size.height);
        CGContextScaleCTM(ctx, 1.0, -1.0);
        CGContextDrawImage(ctx, dest, image);
        CGContextRestoreGState(ctx);
        CGImageRelease(image);
    }
    true
}

fn make_data_provider(pixels: Vec<u32>) -> CGDataProviderRef {
    let byte_len = pixels.len().saturating_mul(BYTES_PER_PIXEL);
    let boxed = Box::new(pixels);
    let data_ptr = boxed.as_ptr().cast::<c_void>();
    let info = Box::into_raw(boxed).cast::<c_void>();
    // SAFETY: `info` owns the heap `Vec<u32>` until `release_pixel_buffer` frees the box.
    let provider = unsafe {
        CGDataProviderCreateWithData(info, data_ptr, byte_len, Some(release_pixel_buffer))
    };
    if provider.is_null() {
        // SAFETY: Creation failed so CoreGraphics will not call `release_pixel_buffer`.
        let _ = unsafe { Box::from_raw(info.cast::<Vec<u32>>()) };
    }
    provider
}

fn make_cg_image(frame: PixelFrame) -> CGImageRef {
    let (w, h) = (frame.width, frame.height);
    let provider = make_data_provider(frame.pixels);
    if provider.is_null() {
        return std::ptr::null_mut();
    }
    let space = create_srgb_colorspace();
    if space.is_null() {
        // SAFETY: `provider` is non-null and released once here.
        unsafe { CGDataProviderRelease(provider) };
        return std::ptr::null_mut();
    }
    let img = create_image_raw(w, h, space, provider);
    // SAFETY: `provider` and `space` are non-null and retained by `img` if creation succeeded.
    unsafe {
        CGDataProviderRelease(provider);
        CGColorSpaceRelease(space);
    }
    img
}

/// Invariant: `space` and `provider` are valid non-null CoreGraphics objects matching `w x h`.
fn create_image_raw(
    w: usize,
    h: usize,
    space: CGColorSpaceRef,
    provider: CGDataProviderRef,
) -> CGImageRef {
    // SAFETY: `space` and `provider` are valid CoreGraphics objects matching `w x h` RGBA8 pixels.
    unsafe {
        CGImageCreate(
            w,
            h,
            BITS_PER_COMPONENT,
            BITS_PER_PIXEL,
            w.saturating_mul(BYTES_PER_PIXEL),
            space,
            CANVAS_BITMAP_INFO,
            provider,
            std::ptr::null(),
            false,
            RENDERING_INTENT_DEFAULT,
        )
    }
}

fn create_srgb_colorspace() -> CGColorSpaceRef {
    // SAFETY: `kCGColorSpaceSRGB` is a CoreGraphics framework constant, with DeviceRGB fallback.
    unsafe {
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        if space.is_null() {
            CGColorSpaceCreateDeviceRGB()
        } else {
            space
        }
    }
}

extern "C" fn release_pixel_buffer(info: *mut c_void, _data: *const c_void, _size: usize) {
    catch_panic((), || {
        if !info.is_null() {
            // SAFETY: `info` was created by `Box::into_raw(Box::new(Vec<u32>))` in `make_cg_image`
            // and CoreGraphics invokes this callback at most once.
            let _ = unsafe { Box::from_raw(info.cast::<Vec<u32>>()) };
        }
    });
}

#[cfg(test)]
mod tests {
    use ofw_raster::{fill_rect, Rect as RasterRect};
    use ofw_ui::Color;

    use super::*;

    extern "C" {
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            space: CGColorSpaceRef,
            bitmap_info: u32,
        ) -> CGContextRef;
        fn CGContextRelease(ctx: CGContextRef);
    }

    fn make_quadrant_canvas() -> Canvas {
        let mut canvas = Canvas::new(2, 2).expect("2x2 canvas");
        let pixels = [
            (0.0, 0.0, 0xFF_00_00),
            (1.0, 0.0, 0x00_FF_00),
            (0.0, 1.0, 0x00_00_FF),
            (1.0, 1.0, 0x10_2F_3B),
        ];
        for (x, y, hex) in pixels {
            fill_rect(
                &mut canvas,
                RasterRect::new(x, y, 1.0, 1.0),
                Color::hex(hex),
            );
        }
        canvas
    }

    fn create_test_bitmap_ctx(out: &mut [u32], space: CGColorSpaceRef) -> CGContextRef {
        // SAFETY: `out` holds 4 `u32` pixels matching `2 x 2` at 8 bytes per row.
        let ctx = unsafe {
            CGBitmapContextCreate(
                out.as_mut_ptr().cast::<c_void>(),
                2,
                2,
                BITS_PER_COMPONENT,
                2 * BYTES_PER_PIXEL,
                space,
                CANVAS_BITMAP_INFO,
            )
        };
        assert!(!ctx.is_null());
        ctx
    }

    fn blit_into_flipped_bitmap(canvas: &Canvas) -> Vec<u32> {
        let mut out = vec![0u32; 4];
        let space = create_srgb_colorspace();
        assert!(!space.is_null());
        let ctx = create_test_bitmap_ctx(&mut out, space);
        // SAFETY: `ctx` is a valid offscreen `CGBitmapContext` simulating AppKit's flipped CTM.
        unsafe {
            CGContextTranslateCTM(ctx, 0.0, 2.0);
            CGContextScaleCTM(ctx, 1.0, -1.0);
            blit_frame(
                ctx,
                NSRect::new(0.0, 0.0, 2.0, 2.0),
                PixelFrame::from_canvas(canvas),
            );
            CGContextRelease(ctx);
            CGColorSpaceRelease(space);
        }
        out
    }

    #[test]
    fn blit_preserves_srgb_channels_and_top_down_orientation() {
        let canvas = make_quadrant_canvas();
        assert_eq!(blit_into_flipped_bitmap(&canvas), canvas.pixels());
    }
}
