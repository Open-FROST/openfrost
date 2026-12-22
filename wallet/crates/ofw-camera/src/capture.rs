//! The session owns one callback reference until the serial queue has drained.

use crate::frames::{publish, Layout, Slot};
use crate::{authorization, mac::contain_panic, preflight, Error, Frames};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};

const UNCHECKED: isize = -1;

type Deliver = unsafe extern "C" fn(*const c_void, *const u8, usize, usize, usize, usize);

extern "C" {
    fn ofw_camera_has_usage_description() -> bool;
    fn ofw_camera_open(
        id: *const u8,
        len: usize,
        context: *const c_void,
        deliver: Deliver,
        status: *mut isize,
    ) -> *mut c_void;
    fn ofw_camera_close(handle: *mut c_void);
}

/// A running capture session. Keep it on its opening thread. Drop stops capture.
pub struct Capture {
    handle: NonNull<c_void>,
    frames: Frames,
}

impl Capture {
    /// Starts the camera selected by [`crate::Device::id`]. Never requests permission.
    /// The host must supply NSCameraUsageDescription even with an existing grant.
    /// Session startup and shutdown can block. Use a worker thread.
    pub fn start(id: &str) -> Result<Self, Error> {
        if id.is_empty() || id.len() > crate::mac::MAX_DEVICE_BYTES {
            return Err(Error::Unavailable);
        }
        // SAFETY: this only inspects the host bundle and returns a boolean.
        let description = unsafe { ofw_camera_has_usage_description() };
        preflight(description, authorization)?;
        let frames = Frames::new()?;
        let context = Arc::as_ptr(&frames.0).cast();
        let mut status = UNCHECKED;
        // SAFETY: open copies id, borrows status only during this call and drains on failure.
        // On success the Arc keeps context alive through close in Drop.
        let raw = unsafe { ofw_camera_open(id.as_ptr(), id.len(), context, deliver, &mut status) };
        let handle = NonNull::new(raw).ok_or_else(|| open_error(status))?;
        Ok(Self { handle, frames })
    }

    /// Clone this handle to read from another thread.
    pub fn frames(&self) -> &Frames {
        &self.frames
    }

    /// Detaches the delegate, stops capture and drains the serial queue.
    pub fn stop(self) {
        drop(self);
    }
}

fn open_error(status: isize) -> Error {
    crate::authorization_from(status)
        .and_then(crate::require_access)
        .err()
        .unwrap_or(Error::Unavailable)
}

impl Drop for Capture {
    fn drop(&mut self) {
        // SAFETY: open returned one retained handle. Close consumes it exactly once,
        // clears the callback on the delivery queue, and finishes before frames drops.
        unsafe { ofw_camera_close(self.handle.as_ptr()) };
        // A busy reader already has a wipe guard.
        self.frames.read(|_, _, _| ());
    }
}

unsafe extern "C" fn deliver(
    context: *const c_void,
    base: *const u8,
    width: usize,
    height: usize,
    stride: usize,
    plane_bytes: usize,
) {
    contain_panic(|| {
        let Some(layout) = Layout::new(width, height, stride, plane_bytes) else {
            return false;
        };
        if base.is_null() {
            return false;
        }
        // SAFETY: the session holds this Arc allocation until the last callback returns.
        let slot = unsafe { &*context.cast::<Mutex<Slot>>() };
        publish(slot, layout, |offset, dest| {
            // SAFETY: the bridge holds a read lock on plane zero of a full-range
            // bi-planar buffer. Layout checks the last row against the plane span. Only visible
            // bytes are initialized, so never form a slice over the padding.
            let row = unsafe { std::slice::from_raw_parts(base.add(offset), dest.len()) };
            dest.copy_from_slice(row);
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_delivery_boundary_checks_lengths_and_skips_padding() {
        let frames = Frames::new().unwrap();
        let context = Arc::as_ptr(&frames.0).cast();
        let row: [u8; 6] = [1, 2, 99, 99, 3, 4];
        // SAFETY: frames owns the context and both visible rows are readable.
        // A shorter declared bound must reject even a physically complete plane.
        unsafe {
            deliver(context, row.as_ptr(), 2, 2, 4, row.len() - 1);
            assert!(frames.read(|_, _, _| ()).is_none());
            deliver(context, row.as_ptr(), 2, 2, 4, row.len());
        }
        frames
            .read(|pixels, _, _| assert_eq!(pixels, [1, 2, 3, 4]))
            .unwrap();
    }

    #[test]
    fn callback_panic_is_contained() {
        assert!(!contain_panic(|| panic!("callback failed")));
    }

    #[test]
    fn invalid_device_id_is_rejected_before_bundle_or_camera_access() {
        for id in ["", &"x".repeat(crate::mac::MAX_DEVICE_BYTES + 1)] {
            assert_eq!(Capture::start(id).err(), Some(Error::Unavailable));
        }
    }

    #[test]
    fn report_the_permission_seen_by_the_native_recheck() {
        use crate::Authorization::{Denied, NotDetermined, Restricted};
        for (status, state) in [(0, NotDetermined), (1, Restricted), (2, Denied)] {
            assert_eq!(open_error(status), Error::Permission(state));
        }
        assert_eq!(open_error(3), Error::Unavailable);
        assert_eq!(open_error(-1), Error::Unavailable);
    }
}
