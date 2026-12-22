//! Keep each property and its lookup key owned through conversion.

use super::Object;
use crate::{properties::Property, MAX_TEXT};
use std::ffi::c_void;
use std::ptr::{self, NonNull};

type Ref = *const c_void;
const UTF8: u32 = 0x0800_0100;
const SIGNED_64: isize = 4;

#[repr(C)]
struct Range {
    location: isize,
    length: isize,
}

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IORegistryEntryCreateCFProperty(entry: u32, key: Ref, alloc: Ref, options: u32) -> Ref;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(value: Ref);
    fn CFGetTypeID(value: Ref) -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(value: Ref, kind: isize, output: *mut i64) -> u8;
    fn CFStringGetTypeID() -> usize;
    fn CFStringCreateWithBytes(
        alloc: Ref,
        bytes: *const u8,
        len: isize,
        enc: u32,
        external: u8,
    ) -> Ref;
    fn CFStringGetLength(value: Ref) -> isize;
    fn CFStringGetBytes(
        value: Ref,
        range: Range,
        encoding: u32,
        loss: u8,
        external: u8,
        buf: *mut u8,
        size: isize,
        used: *mut isize,
    ) -> isize;
}

struct Owned(NonNull<c_void>);

impl Owned {
    fn raw(&self) -> Ref {
        self.0.as_ptr()
    }

    fn key(key: &str) -> Option<Self> {
        let size = isize::try_from(key.len()).ok()?;
        // SAFETY: the bytes are valid UTF-8 for size bytes. Creation copies them at +1.
        let raw = unsafe { CFStringCreateWithBytes(ptr::null(), key.as_ptr(), size, UTF8, 0) };
        NonNull::new(raw.cast_mut()).map(Self)
    }

    fn integer(&self) -> Option<i64> {
        let mut result = 0;
        // SAFETY: the live reference is type-checked before writing the requested i64.
        let ok = unsafe {
            CFGetTypeID(self.raw()) == CFNumberGetTypeID()
                && CFNumberGetValue(self.raw(), SIGNED_64, &mut result) != 0
        };
        ok.then_some(result)
    }

    fn string_range(&self) -> Option<Range> {
        // SAFETY: the live reference must be a string before requesting its UTF-16 length.
        let length = unsafe {
            if CFGetTypeID(self.raw()) != CFStringGetTypeID() {
                return None;
            }
            CFStringGetLength(self.raw())
        };
        if !(1..=MAX_TEXT as isize).contains(&length) {
            return None;
        }
        Some(Range {
            location: 0,
            length,
        })
    }

    fn string(&self) -> Option<String> {
        let range = self.string_range()?;
        let length = range.length;
        let mut bytes = [0; MAX_TEXT];
        let mut used = 0;
        // SAFETY: range covers the checked string. The array and count are writable.
        let copied = unsafe {
            CFStringGetBytes(
                self.raw(),
                range,
                UTF8,
                0,
                0,
                bytes.as_mut_ptr(),
                MAX_TEXT as isize,
                &mut used,
            )
        };
        if copied != length {
            return None;
        }
        let slice = bytes.get(..usize::try_from(used).ok()?)?;
        Some(std::str::from_utf8(slice).ok()?.to_owned())
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: Owned holds one non-null +1 create result until this release.
        unsafe { CFRelease(self.raw()) };
    }
}

pub(super) fn property(entry: &Object, name: &str) -> Option<Property> {
    let key = Owned::key(name)?;
    // SAFETY: both the entry and the key live through the call. A non-null result is +1.
    let raw = unsafe { IORegistryEntryCreateCFProperty(entry.0, key.raw(), ptr::null(), 0) };
    let value = Owned(NonNull::new(raw.cast_mut())?);
    value
        .integer()
        .map(Property::Integer)
        .or_else(|| value.string().map(Property::Text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cf_conversion_never_truncates_at_a_zero_or_multibyte_boundary() {
        for value in ["cell\0port", "Frost ❄", &"x".repeat(MAX_TEXT)] {
            let owned = Owned::key(value).unwrap();
            assert_eq!(owned.string().as_deref(), Some(value));
            assert_eq!(owned.integer(), None);
        }
        let long = Owned::key(&"é".repeat(MAX_TEXT)).unwrap();
        assert!(long.string().is_none());
    }
}
