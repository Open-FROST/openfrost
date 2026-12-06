//! This module draws into pixels that a caller lends, such as a locked Android bitmap, with no
//! pixel buffer of its own.

use std::fmt;

use ofw_secret::wipe;

use crate::canvas::{Color, Rect};
use crate::clip::{Bounds, Clips};
use crate::size::pixel_count;
use crate::target::{Pixels, Spot, Target};

/// Each pixel takes four bytes, one for each channel.
const BYTES_PER_PIXEL: usize = 4;

/// `PixelFormat` gives the order of a pixel's four bytes in memory. Both formats hold
/// premultiplied alpha. A bitmap with straight alpha, such as an Android bitmap with the
/// `ANDROID_BITMAP_FLAGS_ALPHA_UNPREMUL` flag, fits neither format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    /// The bytes hold red, green, blue and alpha, in this order. An Android `ARGB_8888` bitmap
    /// locked through the NDK (`AndroidBitmap_lockPixels`) stores bytes in this order, whereas a
    /// Java `int` colour uses a different layout.
    Rgba8888,
    /// The bytes hold blue, green, red and alpha, in this order, which is the order of a
    /// little-endian `0xAARRGGBB` word.
    Bgra8888,
}

impl PixelFormat {
    /// `decode` reads one pixel's bytes as `0xAARRGGBB`.
    fn decode(self, [b0, b1, b2, b3]: [u8; BYTES_PER_PIXEL]) -> u32 {
        match self {
            PixelFormat::Rgba8888 => u32::from_be_bytes([b3, b0, b1, b2]),
            PixelFormat::Bgra8888 => u32::from_le_bytes([b0, b1, b2, b3]),
        }
    }

    /// `encode` gives the bytes of the pixel `0xAARRGGBB`.
    fn encode(self, pixel: u32) -> [u8; BYTES_PER_PIXEL] {
        match self {
            PixelFormat::Rgba8888 => {
                let [a, r, g, b] = pixel.to_be_bytes();
                [r, g, b, a]
            }
            PixelFormat::Bgra8888 => pixel.to_le_bytes(),
        }
    }
}

/// `PixelLayout` says how a surface's pixels lie in the caller's bytes, row by row from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelLayout {
    /// This is the width in pixels.
    pub width: u32,
    /// This is the height in pixels.
    pub height: u32,
    /// This is the distance in bytes from the start of one row to the start of the row below.
    /// It is at least `width × 4`, and the bytes after the first `width × 4` of each row are
    /// padding.
    pub stride: u32,
    /// This is the order of each pixel's bytes.
    pub format: PixelFormat,
}

/// `SurfaceError` says why [`Surface::new`] refused a caller's bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceError {
    /// A side is zero or over [`crate::MAX_SIDE`], or the area is over [`crate::MAX_PIXELS`].
    Size,
    /// The stride is shorter than one row of pixels.
    Stride,
    /// The bytes don't number exactly `stride × height`.
    Length,
}

impl fmt::Display for SurfaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SurfaceError::Size => "the surface's size is outside the raster limits",
            SurfaceError::Stride => "the surface's stride is shorter than a row of pixels",
            SurfaceError::Length => "the surface's bytes don't fill its rows exactly",
        })
    }
}

impl std::error::Error for SurfaceError {}

/// `Surface` draws into pixels that the caller owns, such as a locked Android bitmap.
///
/// Every drawing call blends source-over into the surface, inside the current clip, exactly as
/// into a [`Canvas`](crate::Canvas). Drawing reads and writes only the first `width × 4` bytes of
/// each row, so the padding in each row keeps the bytes the caller gave. [`Surface::wipe`] writes
/// zero to every byte, padding included. The surface keeps no copy of the pixels, so it has no
/// `Clone`, and its `Debug` shows the layout and no pixels.
pub struct Surface<'a> {
    pixels: &'a mut [u8],
    layout: PixelLayout,
    clips: Clips,
}

impl<'a> Surface<'a> {
    /// `new` lends `pixels` to a surface laid out as `layout`.
    ///
    /// # Errors
    ///
    /// It gives [`SurfaceError::Size`] for a zero side, a side over [`crate::MAX_SIDE`] or an
    /// area over [`crate::MAX_PIXELS`]. It next gives [`SurfaceError::Stride`] for a stride
    /// shorter than `width × 4`. Last, it gives [`SurfaceError::Length`] when `pixels` doesn't
    /// hold exactly `stride × height` bytes.
    pub fn new(pixels: &'a mut [u8], layout: PixelLayout) -> Result<Surface<'a>, SurfaceError> {
        pixel_count(layout.width, layout.height).ok_or(SurfaceError::Size)?;
        let stride = layout.stride as usize;
        if stride < layout.width as usize * BYTES_PER_PIXEL {
            return Err(SurfaceError::Stride);
        }
        if stride.checked_mul(layout.height as usize) != Some(pixels.len()) {
            return Err(SurfaceError::Length);
        }
        Ok(Surface {
            pixels,
            layout,
            clips: Clips::new(layout.width, layout.height),
        })
    }

    /// `layout` gives the surface's size, stride and pixel format.
    pub fn layout(&self) -> PixelLayout {
        self.layout
    }

    /// `clear` sets every pixel to `color`, without blending, and ignores the clip. It leaves the
    /// padding alone.
    pub fn clear(&mut self, color: Color) {
        let pixel = self.layout.format.encode(color.premultiplied());
        let row = self.layout.width as usize * BYTES_PER_PIXEL;
        for line in self.pixels.chunks_exact_mut(self.layout.stride as usize) {
            for slot in line[..row].chunks_exact_mut(BYTES_PER_PIXEL) {
                slot.copy_from_slice(&pixel);
            }
        }
    }

    /// `push_clip` limits drawing to `rect` within the current clip, until the matching
    /// [`Surface::pop_clip`]. Each edge rounds as [`Canvas::push_clip`](crate::Canvas::push_clip)
    /// describes.
    pub fn push_clip(&mut self, rect: Rect) {
        self.clips.push(rect);
    }

    /// `pop_clip` restores the clip from before the last [`Surface::push_clip`]. A `pop_clip`
    /// without a `push_clip` panics in debug builds, and leaves the whole surface as the clip in
    /// release builds.
    pub fn pop_clip(&mut self) {
        self.clips.pop();
    }

    /// `wipe` writes zero to every byte the surface borrows, padding included, with volatile
    /// writes that the compiler keeps. It ignores the clip.
    pub fn wipe(&mut self) {
        wipe(self.pixels);
    }

    /// `offset` gives where the pixel at `at` starts in the bytes.
    fn offset(&self, at: Spot) -> usize {
        at.y as usize * self.layout.stride as usize + at.x as usize * BYTES_PER_PIXEL
    }
}

impl Pixels for Surface<'_> {
    fn clip(&self) -> Bounds {
        self.clips.current()
    }

    fn get(&self, at: Spot) -> u32 {
        let start = self.offset(at);
        let mut bytes = [0; BYTES_PER_PIXEL];
        bytes.copy_from_slice(&self.pixels[start..start + BYTES_PER_PIXEL]);
        self.layout.format.decode(bytes)
    }

    fn set(&mut self, at: Spot, pixel: u32) {
        let start = self.offset(at);
        let bytes = self.layout.format.encode(pixel);
        self.pixels[start..start + BYTES_PER_PIXEL].copy_from_slice(&bytes);
    }
}

impl Target for Surface<'_> {}

impl fmt::Debug for Surface<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Surface")
            .field("layout", &self.layout)
            .field("clips", &self.clips.depth())
            .finish_non_exhaustive()
    }
}
