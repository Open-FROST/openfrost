//! A single reusable slot shared by capture and the QR reader.

use crate::Error;
use ofw_secret::{wipe, Secret};
use std::sync::{Arc, Mutex, TryLockError};

#[cfg(test)]
mod tests;

// Match the QR reader's borrowed-image limits so it never downsamples our frames.
const MAX_SIDE: usize = 1_920;
const MAX_PIXELS: usize = MAX_SIDE * 1_080;
const MAX_STRIDE: usize = 4_096;

#[derive(Clone, Copy)]
pub(crate) struct Layout {
    width: usize,
    height: usize,
    stride: usize,
}

impl Layout {
    pub(crate) fn new(
        width: usize,
        height: usize,
        stride: usize,
        available: usize,
    ) -> Option<Self> {
        if !(1..=MAX_SIDE).contains(&width)
            || !(1..=MAX_SIDE).contains(&height)
            || width * height > MAX_PIXELS
            || !(width..=MAX_STRIDE).contains(&stride)
        {
            return None;
        }
        // The last row need not have trailing padding.
        let end = stride.checked_mul(height - 1)?.checked_add(width)?;
        (end <= available).then_some(Self {
            width,
            height,
            stride,
        })
    }
}

pub(crate) struct Slot {
    pixels: Secret,
    pending: Option<Layout>,
}

impl Slot {
    fn wipe(&mut self) {
        if let Some(layout) = self.pending.take() {
            wipe(&mut self.pixels.as_mut_bytes()[..layout.width * layout.height]);
        }
    }
}

// Wipe even if the reader unwinds or filling the slot fails partway.
struct Clear<'a>(&'a mut Slot);

impl Drop for Clear<'_> {
    fn drop(&mut self) {
        self.0.wipe();
    }
}

/// A clone shares the same one-frame buffer. Writers never wait for the reader.
#[derive(Clone)]
pub struct Frames(pub(crate) Arc<Mutex<Slot>>);

impl Frames {
    /// Allocates one fixed 1,920 × 1,080 byte buffer.
    /// Returns [`Error::Allocation`] if the pixel storage cannot be reserved.
    pub fn new() -> Result<Self, Error> {
        Self::with_capacity(MAX_PIXELS)
    }

    fn with_capacity(capacity: usize) -> Result<Self, Error> {
        let mut pixels = Secret::try_with_capacity(capacity).map_err(|_| Error::Allocation)?;
        // A reserved Secret starts empty. Expose every row without a frame-sized stack copy.
        for _ in 0..MAX_PIXELS / MAX_SIDE {
            pixels
                .push_bytes(&[0; MAX_SIDE])
                .map_err(|_| Error::Allocation)?;
        }
        Ok(Self(Arc::new(Mutex::new(Slot {
            pixels,
            pending: None,
        }))))
    }

    /// Offers a borrowed 8-bit luma plane. Returns false for a busy slot or invalid layout.
    /// Each side must fit 1,920, the area 2,073,600 and the stride 4,096 bytes.
    /// The caller still owns the source and is responsible for clearing it.
    pub fn offer(&self, pixels: &[u8], width: usize, height: usize, stride: usize) -> bool {
        let Some(layout) = Layout::new(width, height, stride, pixels.len()) else {
            return false;
        };
        publish(&self.0, layout, |offset, dest| {
            dest.copy_from_slice(&pixels[offset..offset + dest.len()]);
        })
    }

    /// Borrows the newest packed frame once as pixels, width and height.
    /// Returns `None` if busy or empty. Wipes the frame before returning.
    pub fn read<T>(&self, read: impl FnOnce(&[u8], usize, usize) -> T) -> Option<T> {
        let mut slot = try_slot(&self.0)?;
        let layout = slot.pending?;
        let clear = Clear(&mut slot);
        let bytes = &clear.0.pixels.as_bytes()[..layout.width * layout.height];
        Some(read(bytes, layout.width, layout.height))
    }
}

fn try_slot(slot: &Mutex<Slot>) -> Option<std::sync::MutexGuard<'_, Slot>> {
    match slot.try_lock() {
        Ok(slot) => Some(slot),
        Err(TryLockError::WouldBlock) => None,
        // Clear runs before a panic can poison the lock.
        Err(TryLockError::Poisoned(error)) => Some(error.into_inner()),
    }
}

pub(crate) fn publish(
    slot: &Mutex<Slot>,
    layout: Layout,
    mut row: impl FnMut(usize, &mut [u8]),
) -> bool {
    let Some(mut slot) = try_slot(slot) else {
        return false;
    };
    slot.wipe();
    slot.pending = Some(layout);
    let clear = Clear(&mut slot);
    let bytes = &mut clear.0.pixels.as_mut_bytes()[..layout.width * layout.height];
    for (y, dest) in bytes.chunks_exact_mut(layout.width).enumerate() {
        row(y * layout.stride, dest);
    }
    // Transfer responsibility for wiping the complete frame to the reader or next writer.
    std::mem::forget(clear);
    true
}
