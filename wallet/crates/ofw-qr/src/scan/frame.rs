//! Borrowed 8-bit grayscale frames and bounded working-image downsampling.

use std::fmt;

/// Maximum width or height accepted by [`Frame::new`].
pub const MAX_FRAME_SIDE: usize = 4_096;

const MAX_WORK_SIDE: usize = 1_920;
const MAX_WORK_PIXELS: usize = 1_920 * 1_080;

/// Reasons that [`Frame::new`] refuses a buffer and its dimensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    /// Width or height is zero.
    Empty,
    /// Width or height exceeds [`MAX_FRAME_SIDE`].
    TooLarge,
    /// Row stride is smaller than the frame width.
    BadStride,
    /// The buffer holds fewer bytes than `stride * (height - 1) + width`.
    ShortBuffer,
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("frame width and height must be nonzero"),
            Self::TooLarge => f.write_str("frame side exceeds maximum allowed size"),
            Self::BadStride => f.write_str("frame stride is smaller than frame width"),
            Self::ShortBuffer => f.write_str("frame buffer is shorter than required"),
        }
    }
}

impl std::error::Error for FrameError {}

/// A validated, borrowed 8-bit grayscale camera frame.
#[derive(Clone, Copy)]
pub struct Frame<'a> {
    pixels: &'a [u8],
    width: usize,
    height: usize,
    stride: usize,
}

impl fmt::Debug for Frame<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Frame")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("stride", &self.stride)
            .finish()
    }
}

impl<'a> Frame<'a> {
    /// Validates dimensions, row stride and buffer length for a grayscale frame.
    pub fn new(
        pixels: &'a [u8],
        width: usize,
        height: usize,
        stride: usize,
    ) -> Result<Frame<'a>, FrameError> {
        if width == 0 || height == 0 {
            return Err(FrameError::Empty);
        }
        if width > MAX_FRAME_SIDE || height > MAX_FRAME_SIDE {
            return Err(FrameError::TooLarge);
        }
        if stride < width {
            return Err(FrameError::BadStride);
        }
        let needed = stride
            .checked_mul(height - 1)
            .and_then(|prefix| prefix.checked_add(width))
            .ok_or(FrameError::ShortBuffer)?;
        if pixels.len() < needed {
            return Err(FrameError::ShortBuffer);
        }
        Ok(Frame {
            pixels,
            width,
            height,
            stride,
        })
    }

    pub(crate) fn width(&self) -> usize {
        self.width
    }

    pub(crate) fn height(&self) -> usize {
        self.height
    }

    pub(crate) fn row(&self, y: usize) -> Option<&'a [u8]> {
        if y >= self.height {
            return None;
        }
        let start = y * self.stride;
        self.pixels.get(start..start + self.width)
    }
}

/// Working grayscale image capped at 1,920 pixels a side and 1,920 x 1,080 pixels total.
pub(crate) enum WorkImage<'a> {
    Borrowed(Frame<'a>),
    Owned {
        width: usize,
        height: usize,
        pixels: Vec<u8>,
    },
}

fn downsample_step(width: usize, height: usize) -> usize {
    let mut step = width
        .div_ceil(MAX_WORK_SIDE)
        .max(height.div_ceil(MAX_WORK_SIDE))
        .max(1);
    while width.div_ceil(step) * height.div_ceil(step) > MAX_WORK_PIXELS {
        step += 1;
    }
    step
}

fn box_average_block(frame: &Frame<'_>, x0: usize, y0: usize, step: usize) -> u8 {
    let x1 = (x0 + step).min(frame.width());
    let y1 = (y0 + step).min(frame.height());
    let mut sum = 0u32;
    let mut count = 0u32;
    for y in y0..y1 {
        if let Some(row) = frame.row(y) {
            if let Some(span) = row.get(x0..x1) {
                for &px in span {
                    sum += u32::from(px);
                }
                count += span.len() as u32;
            }
        }
    }
    sum.checked_div(count).unwrap_or(0) as u8
}

impl<'a> WorkImage<'a> {
    /// Borrows `frame` when it fits the working limits, or box-averages it down to fit.
    #[allow(dead_code)] // Wired into `scan::read` in commit 6.
    pub(crate) fn from_frame(frame: &Frame<'a>) -> Self {
        let (w, h) = (frame.width(), frame.height());
        if w <= MAX_WORK_SIDE && h <= MAX_WORK_SIDE && w * h <= MAX_WORK_PIXELS {
            return Self::Borrowed(*frame);
        }
        let step = downsample_step(w, h);
        let out_w = w.div_ceil(step);
        let out_h = h.div_ceil(step);
        let mut pixels = Vec::with_capacity(out_w * out_h);
        for oy in 0..out_h {
            let y0 = oy * step;
            for ox in 0..out_w {
                pixels.push(box_average_block(frame, ox * step, y0, step));
            }
        }
        Self::Owned {
            width: out_w,
            height: out_h,
            pixels,
        }
    }

    pub(crate) fn width(&self) -> usize {
        match self {
            Self::Borrowed(frame) => frame.width(),
            Self::Owned { width, .. } => *width,
        }
    }

    pub(crate) fn height(&self) -> usize {
        match self {
            Self::Borrowed(frame) => frame.height(),
            Self::Owned { height, .. } => *height,
        }
    }

    pub(crate) fn row(&self, y: usize) -> Option<&[u8]> {
        match self {
            Self::Borrowed(frame) => frame.row(y),
            Self::Owned {
                width,
                height,
                pixels,
            } => {
                if y >= *height {
                    return None;
                }
                pixels.get(y * *width..(y + 1) * *width)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_validation_rejects_bad_inputs_and_accepts_camera_strides() {
        assert_eq!(Frame::new(&[], 0, 10, 10).unwrap_err(), FrameError::Empty);
        assert_eq!(Frame::new(&[], 10, 0, 10).unwrap_err(), FrameError::Empty);
        assert_eq!(
            Frame::new(&[], MAX_FRAME_SIDE + 1, 1, MAX_FRAME_SIDE + 1).unwrap_err(),
            FrameError::TooLarge
        );
        assert_eq!(
            Frame::new(&[], 1, MAX_FRAME_SIDE + 1, 1).unwrap_err(),
            FrameError::TooLarge
        );
        assert_eq!(
            Frame::new(&[0; 20], 10, 2, 9).unwrap_err(),
            FrameError::BadStride
        );
        assert_eq!(
            Frame::new(&[0; 16], 4, 4, usize::MAX).unwrap_err(),
            FrameError::ShortBuffer
        );
        assert_eq!(
            Frame::new(&[0; 41], 10, 3, 16).unwrap_err(),
            FrameError::ShortBuffer
        );
        let ok = Frame::new(&[7; 42], 10, 3, 16).unwrap();
        assert_eq!(ok.row(2), Some([7u8; 10].as_slice()));
        assert!(Frame::new(&[0; 100], 10, 3, 16).is_ok());
        assert!(Frame::new(&[0; 10], 10, 1, 64).is_ok());
    }

    #[test]
    fn work_image_downsamples_oversized_frames_within_caps() {
        let big = vec![120u8; MAX_FRAME_SIDE * 2_160];
        let frame = Frame::new(&big, MAX_FRAME_SIDE, 2_160, MAX_FRAME_SIDE).unwrap();
        let work = WorkImage::from_frame(&frame);
        assert_eq!((work.width(), work.height()), (1_366, 720));
        assert_eq!(work.row(0).unwrap()[0], 120);

        let sq = vec![80u8; 1_920 * 1_920];
        let sq_frame = Frame::new(&sq, 1_920, 1_920, 1_920).unwrap();
        let sq_work = WorkImage::from_frame(&sq_frame);
        assert_eq!((sq_work.width(), sq_work.height()), (960, 960));
    }
}
