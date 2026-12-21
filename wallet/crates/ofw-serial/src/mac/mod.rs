//! IOSerialBSDClient supplies the callout. Only a USB device ancestor supplies the ids.

mod cf;

use super::properties::{parse, Properties, CALLOUT, NAME, PRODUCT, SERIAL, VENDOR};
use super::{Error, PortInfo, MAX_ENTRIES, MAX_PARENTS};
use std::ffi::{c_char, c_void};

const SUCCESS: i32 = 0;
const MAIN_PORT: u32 = 0;
const NO_OBJECT: u32 = 0;
// IOReturn.h names this status kIOReturnNoDevice. The root has no parent.
const NO_DEVICE: i32 = 0xe000_02c0u32 as i32;

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingServices(port: u32, matching: *mut c_void, iter: *mut u32) -> i32;
    fn IOIteratorNext(iter: u32) -> u32;
    fn IOIteratorIsValid(iter: u32) -> libc::boolean_t;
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
    fn from_result(code: i32, handle: u32) -> Result<Option<Self>, Error> {
        // Take ownership before checking status so a nonzero output cannot leak.
        let object = (handle != NO_OBJECT).then(|| Self(handle));
        if code != SUCCESS {
            return Err(Error::Registry(code));
        }
        Ok(object)
    }

    fn parent_result(code: i32, handle: u32) -> Result<Option<Self>, Error> {
        if code == NO_DEVICE && handle == NO_OBJECT {
            return Ok(None);
        }
        Self::from_result(code, handle)
    }

    fn parent(&self) -> Result<Option<Self>, Error> {
        let mut handle = NO_OBJECT;
        // SAFETY: self is a live registry entry, the plane is terminated and handle is writable.
        let code =
            unsafe { IORegistryEntryGetParentEntry(self.0, c"IOService".as_ptr(), &mut handle) };
        Self::parent_result(code, handle)
    }

    fn is_usb_device(&self) -> bool {
        // SAFETY: self remains live and both class names are static C strings.
        unsafe {
            IOObjectConformsTo(self.0, c"IOUSBHostDevice".as_ptr()) != 0
                || IOObjectConformsTo(self.0, c"IOUSBDevice".as_ptr()) != 0
        }
    }
}

fn serial_clients() -> Result<Option<Object>, Error> {
    // SAFETY: this static class name is NUL-terminated.
    let matching = unsafe { IOServiceMatching(c"IOSerialBSDClient".as_ptr()) };
    if matching.is_null() {
        return Err(Error::Io(std::io::ErrorKind::OutOfMemory.into()));
    }
    let mut iter = NO_OBJECT;
    // SAFETY: the call consumes the +1 dictionary even on failure. iter is writable.
    let code = unsafe { IOServiceGetMatchingServices(MAIN_PORT, matching, &mut iter) };
    Object::from_result(code, iter)
}

fn inspect(mut entry: Object) -> Result<Option<PortInfo>, Error> {
    let Some(path) = cf::property(&entry, CALLOUT) else {
        return Ok(None);
    };
    let mut props = Properties::new();
    props.insert(CALLOUT, path);
    for _ in 0..MAX_PARENTS {
        let Some(parent) = entry.parent()? else {
            return Ok(None);
        };
        entry = parent;
        if entry.is_usb_device() {
            for key in [VENDOR, PRODUCT, SERIAL, NAME] {
                if let Some(value) = cf::property(&entry, key) {
                    props.insert(key, value);
                }
            }
            return Ok(parse(&props));
        }
    }
    Ok(None)
}

pub(super) fn list() -> Result<Vec<PortInfo>, Error> {
    let Some(iter) = serial_clients()? else {
        return Ok(Vec::new());
    };
    let mut ports = Vec::new();
    for count in 0..=MAX_ENTRIES {
        // SAFETY: iter owns a live iterator. Each nonzero result transfers one reference.
        let next = unsafe { IOIteratorNext(iter.0) };
        if next == NO_OBJECT {
            // SAFETY: iter remains live until the end of the scan.
            let valid = unsafe { IOIteratorIsValid(iter.0) } != 0;
            return finish(ports, valid);
        }
        let entry = Object(next);
        if count == MAX_ENTRIES {
            return Err(Error::ScanLimit);
        }
        if let Some(port) = inspect(entry)? {
            ports.push(port);
        }
    }
    Err(Error::ScanLimit)
}

fn finish(ports: Vec<PortInfo>, valid: bool) -> Result<Vec<PortInfo>, Error> {
    if !valid {
        return Err(Error::ScanInvalidated);
    }
    Ok(ports)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAILURE: i32 = libc::KERN_FAILURE;

    extern "C" {
        fn IORegistryGetRootEntry(port: u32) -> u32;
        fn IORegistryCreateIterator(
            port: u32,
            plane: *const c_char,
            options: u32,
            iter: *mut u32,
        ) -> i32;
        fn IOObjectRetain(object: u32) -> i32;
        fn IOObjectGetUserRetainCount(object: u32) -> u32;
    }

    #[test]
    fn parent_lookup_reports_registry_failures_but_accepts_the_root() {
        // SAFETY: MAIN_PORT selects the default registry. A nonzero result transfers ownership.
        let handle = unsafe { IORegistryGetRootEntry(MAIN_PORT) };
        let root = Object::from_result(SUCCESS, handle).unwrap().unwrap();
        assert!(matches!(root.parent(), Ok(None)));
        assert!(matches!(
            Object::parent_result(SUCCESS, NO_OBJECT),
            Ok(None)
        ));
        assert!(matches!(
            Object::parent_result(FAILURE, NO_OBJECT),
            Err(Error::Registry(FAILURE))
        ));
    }

    #[test]
    fn empty_match_is_distinct_from_failure() {
        assert!(matches!(Object::from_result(SUCCESS, NO_OBJECT), Ok(None)));
        assert!(matches!(
            Object::from_result(FAILURE, NO_OBJECT),
            Err(Error::Registry(FAILURE))
        ));
    }

    #[test]
    fn error_releases_an_owned_output() {
        // A private iterator keeps the count independent of other registry users.
        let mut iter = NO_OBJECT;
        // SAFETY: the plane is terminated, zero selects default options and iter is writable.
        let code =
            unsafe { IORegistryCreateIterator(MAIN_PORT, c"IOService".as_ptr(), 0, &mut iter) };
        let owner = Object::from_result(code, iter).unwrap().unwrap();
        // SAFETY: owner keeps the iterator live. Retain supplies a second owned reference.
        let code = unsafe { IOObjectRetain(owner.0) };
        assert_eq!(code, SUCCESS);
        assert!(matches!(
            Object::from_result(FAILURE, owner.0),
            Err(Error::Registry(FAILURE))
        ));
        // SAFETY: owner keeps the original reference live through the query.
        let count = unsafe { IOObjectGetUserRetainCount(owner.0) };
        assert_eq!(count, 1);
    }

    #[test]
    fn invalidated_iterator_cannot_publish_a_partial_snapshot() {
        let port = PortInfo {
            path: "/dev/cu.test".into(),
            vendor_id: 1,
            product_id: 2,
            serial_number: None,
            product_name: None,
        };
        assert_eq!(finish(vec![port.clone()], true).unwrap().len(), 1);
        assert!(matches!(
            finish(vec![port], false),
            Err(Error::ScanInvalidated)
        ));
    }
}
