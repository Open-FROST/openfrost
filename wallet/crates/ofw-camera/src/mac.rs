//! The Objective-C boundary owns all autoreleased objects and completion blocks.

use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::{authorization_from, request_if_needed, Authorization, Device, Error};

type Visit = unsafe extern "C" fn(*mut c_void, *const u8, usize, *const u8, usize, isize) -> bool;

extern "C" {
    fn ofw_camera_devices(context: *mut c_void, visit: Visit) -> bool;
    fn ofw_camera_authorization() -> isize;
    fn ofw_camera_request() -> isize;
}

/// Lists available video devices without creating an input or prompting.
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
        // SAFETY: the bridge lends both non-null UTF-8 ranges for this call.
        let (id, name) = unsafe {
            (
                std::slice::from_raw_parts(id, id_len),
                std::slice::from_raw_parts(name, name_len),
            )
        };
        let Some(device) = Device::from_bytes(id, name, position) else {
            return false;
        };
        // SAFETY: devices lends exclusive access to the list for synchronous visits.
        unsafe { &mut *context.cast::<Vec<Device>>() }.push(device);
        true
    })
}
