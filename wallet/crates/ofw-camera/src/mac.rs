//! The Objective-C boundary owns all autoreleased objects and completion blocks.

use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::{authorization_from, request_if_needed, Authorization, Device, Error};

// Mirror the fixed native bounds before constructing Rust slices or allocating.
const MAX_DEVICES: usize = 64;
pub(super) const MAX_DEVICE_BYTES: usize = 1_024;

type Visit = unsafe extern "C" fn(*mut c_void, *const u8, usize, *const u8, usize, isize) -> bool;

extern "C" {
    fn ofw_camera_devices(context: *mut c_void, visit: Visit) -> bool;
    fn ofw_camera_authorization() -> isize;
    fn ofw_camera_request() -> isize;
}

/// Lists usable entries among the first 64 video devices without prompting.
/// Skips missing, invalid or overlong IDs and names (1,024 UTF-8 bytes each).
pub fn devices() -> Result<Vec<Device>, Error> {
    let mut list = Vec::<Device>::new();
    let context = std::ptr::from_mut(&mut list).cast();
    // SAFETY: enumeration calls visit serially and synchronously and never saves context.
    if unsafe { ofw_camera_devices(context, visit) } {
        Ok(list)
    } else {
        Err(Error::Unavailable)
    }
}

/// Reads the application's current camera access without requesting it.
pub fn authorization() -> Result<Authorization, Error> {
    // SAFETY: the bridge returns an integer status and takes no pointers.
    authorization_from(unsafe { ofw_camera_authorization() })
}

/// Requests camera access if undecided. Call only after a user action.
///
/// Returns the status before the request. Poll [`authorization`] for the
/// eventual decision. The app bundle must supply NSCameraUsageDescription.
pub fn request_access() -> Result<Authorization, Error> {
    request_if_needed(authorization(), || {
        // SAFETY: the completion block has no borrowed Rust state.
        match unsafe { ofw_camera_request() } {
            1 => Ok(()),
            0 => Err(Error::MissingUsageDescription),
            _ => Err(Error::Unavailable),
        }
    })
}

pub(super) fn contain_panic(body: impl FnOnce() -> bool) -> bool {
    match catch_unwind(AssertUnwindSafe(body)) {
        Ok(result) => result,
        Err(payload) => {
            // Even the destructor of a panic payload can panic.
            std::mem::forget(payload);
            false
        }
    }
}

unsafe extern "C" fn visit(
    context: *mut c_void,
    id: *const u8,
    id_len: usize,
    name: *const u8,
    name_len: usize,
    position: isize,
) -> bool {
    contain_panic(|| {
        // SAFETY: devices lends exclusive access to the list for synchronous visits.
        let list = unsafe { &mut *context.cast::<Vec<Device>>() };
        if list.len() >= MAX_DEVICES || !valid_text(id, id_len) || !valid_text(name, name_len) {
            return true;
        }
        // SAFETY: each count comes from the same bounded copy into a native array
        // that remains initialized and live for the duration of this callback.
        let (id, name) = unsafe {
            (
                std::slice::from_raw_parts(id, id_len),
                std::slice::from_raw_parts(name, name_len),
            )
        };
        if let Some(device) = Device::from_bytes(id, name, position) {
            list.push(device);
        }
        true
    })
}

fn valid_text(bytes: *const u8, len: usize) -> bool {
    !bytes.is_null() && (1..=MAX_DEVICE_BYTES).contains(&len)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(list: &mut Vec<Device>, key: &[u8], name: &[u8]) -> bool {
        // SAFETY: the list is exclusively borrowed and both ranges last for the call.
        unsafe {
            visit(
                std::ptr::from_mut(list).cast(),
                key.as_ptr(),
                key.len(),
                name.as_ptr(),
                name.len(),
                0,
            )
        }
    }

    #[test]
    fn skip_invalid_entries_and_keep_later_devices() {
        let mut list = Vec::new();
        for invalid in [b"".as_slice(), &[0xff], &[b'x'; 1_025]] {
            assert!(offer(&mut list, invalid, b"bad"));
            assert!(offer(&mut list, b"bad", invalid));
        }
        assert!(offer(&mut list, b"usb", "Cámara".as_bytes()));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "usb");
    }

    #[test]
    fn cap_accepted_devices() {
        let mut list = Vec::new();
        for _ in 0..100 {
            assert!(offer(&mut list, b"key", b"name"));
        }
        assert_eq!(list.len(), 64);
    }
}
