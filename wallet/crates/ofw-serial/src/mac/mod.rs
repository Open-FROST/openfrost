//! IOSerialBSDClient supplies the callout. Only a USB device ancestor supplies the ids.

mod cf;

use super::properties::{parse, Properties, CALLOUT, NAME, PRODUCT, SERIAL, VENDOR};
use super::{Error, PortInfo, MAX_ENTRIES, MAX_PARENTS};
use std::ffi::{c_char, c_void};

const SUCCESS: i32 = 0;
const MAIN_PORT: u32 = 0;
const NO_OBJECT: u32 = 0;

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingServices(port: u32, matching: *mut c_void, iter: *mut u32) -> i32;
    fn IOIteratorNext(iter: u32) -> u32;
    fn IOObjectRelease(object: u32) -> i32;
    fn IOObjectConformsTo(object: u32, name: *const c_char) -> u32;
    fn IORegistryEntryGetParentEntry(entry: u32, plane: *const c_char, parent: *mut u32) -> i32;
}

/// One owned IOKit reference, including iterators.
struct Object(u32);

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: each nonzero handle was returned at +1 and has exactly one Object.
        unsafe { IOObjectRelease(self.0) };
    }
}

impl Object {
    fn parent(&self) -> Option<Self> {
        let mut handle = NO_OBJECT;
        // SAFETY: self is a live registry entry, the plane is terminated and handle is writable.
        let code =
            unsafe { IORegistryEntryGetParentEntry(self.0, c"IOService".as_ptr(), &mut handle) };
        (code == SUCCESS && handle != NO_OBJECT).then(|| Self(handle))
    }

    fn is_usb_device(&self) -> bool {
        // SAFETY: self remains live and both class names are static C strings.
        unsafe {
            IOObjectConformsTo(self.0, c"IOUSBHostDevice".as_ptr()) != 0
                || IOObjectConformsTo(self.0, c"IOUSBDevice".as_ptr()) != 0
        }
    }
}

fn serial_clients() -> Result<Object, Error> {
    // SAFETY: this static class name is NUL-terminated.
    let matching = unsafe { IOServiceMatching(c"IOSerialBSDClient".as_ptr()) };
    if matching.is_null() {
        return Err(Error::Io(std::io::ErrorKind::OutOfMemory.into()));
    }
    let mut iter = NO_OBJECT;
    // SAFETY: the call consumes the +1 dictionary even on failure. iter is writable.
    let code = unsafe { IOServiceGetMatchingServices(MAIN_PORT, matching, &mut iter) };
    if code != SUCCESS || iter == NO_OBJECT {
        return Err(Error::Registry(code));
    }
    Ok(Object(iter))
}

fn inspect(mut entry: Object) -> Option<PortInfo> {
    let mut props = Properties::new();
    props.insert(CALLOUT, cf::property(&entry, CALLOUT)?);
    for _ in 0..MAX_PARENTS {
        entry = entry.parent()?;
        if entry.is_usb_device() {
            for key in [VENDOR, PRODUCT, SERIAL, NAME] {
                if let Some(value) = cf::property(&entry, key) {
                    props.insert(key, value);
                }
            }
            return parse(&props);
        }
    }
    None
}

pub(super) fn list() -> Result<Vec<PortInfo>, Error> {
    let iter = serial_clients()?;
    let mut ports = Vec::new();
    for count in 0..=MAX_ENTRIES {
        // SAFETY: iter owns a live iterator. Each nonzero result transfers one reference.
        let next = unsafe { IOIteratorNext(iter.0) };
        if next == NO_OBJECT {
            return Ok(ports);
        }
        let entry = Object(next);
        if count == MAX_ENTRIES {
            return Err(Error::ScanLimit);
        }
        if let Some(port) = inspect(entry) {
            ports.push(port);
        }
    }
    Err(Error::ScanLimit)
}
