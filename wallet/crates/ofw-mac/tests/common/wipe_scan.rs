//! `ScanOnFree` is a global allocator for tests proving that secrets are wiped before release.
//!
//! It inspects the secret's own buffer when the armed test thread frees it. An unwiped secret
//! still holds the marker bytes at that point, while a wiped one holds zeros. It also inspects
//! every marker-sized block the armed thread allocates, which catches a copy of the secret, such
//! as a cloned display string. Those blocks start zeroed, so every byte the scan reads is
//! initialized.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

/// `MARKER` stands in for a typed password.
const MARKER: &str = "ofw-batch-wipe-marker-91c4f";

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static LEAKED: Cell<bool> = const { Cell::new(false) };
    /// `SECRET` holds the address of the buffer `secret_string` filled with the marker. Besides
    /// the tracked copies, it is the only block the scanner reads, since any other block's bytes
    /// might be uninitialized.
    static SECRET: Cell<usize> = const { Cell::new(0) };
    /// `COPIES` holds the marker-sized blocks allocated while armed and not yet freed.
    static COPIES: [Cell<usize>; COPY_SLOTS] = const { [const { Cell::new(0) }; COPY_SLOTS] };
    /// `OVERFLOWED` records that a marker-sized block found no free slot and went unscanned.
    static OVERFLOWED: Cell<bool> = const { Cell::new(false) };
}

/// `COPY_SLOTS` bounds the marker-sized blocks live at once that one run tracks. A run that
/// needs more fails, so no block goes unscanned.
const COPY_SLOTS: usize = 64;

struct ScanOnFree;

// SAFETY: Every call forwards to `System`, which zeroes the marker-sized blocks of an armed run;
// `dealloc` only reads a block before freeing it.
unsafe impl GlobalAlloc for ScanOnFree {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !is_armed_copy_size(layout) {
            // SAFETY: `layout` comes from the caller unchanged, as `GlobalAlloc::alloc` requires.
            return unsafe { System.alloc(layout) };
        }
        // SAFETY: as above; a zeroed block keeps every byte initialized for the scan at free.
        let ptr = unsafe { System.alloc_zeroed(layout) };
        track_copy(ptr);
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let secret = is_armed_secret(ptr, layout);
        if secret {
            SECRET.with(|slot| slot.set(0));
        }
        if untrack_copy(ptr, layout) || secret {
            // SAFETY: `ptr` is the secret's buffer, which `secret_string` filled with all
            // `MARKER.len()` bytes, or a tracked block that started zeroed; it stays allocated
            // until `System.dealloc` below, and writes to it store initialized bytes only.
            let block = unsafe { std::slice::from_raw_parts(ptr, layout.size()) };
            if block == MARKER.as_bytes() {
                LEAKED.with(|leaked| leaked.set(true));
            }
        }
        // SAFETY: `ptr` and `layout` come from a matching `alloc` call on `System`.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: ScanOnFree = ScanOnFree;

fn is_armed_secret(ptr: *mut u8, layout: Layout) -> bool {
    layout.size() == MARKER.len() && ARMED.with(Cell::get) && SECRET.with(Cell::get) == ptr as usize
}

fn is_armed_copy_size(layout: Layout) -> bool {
    layout.size() == MARKER.len() && ARMED.with(Cell::get)
}

fn track_copy(ptr: *mut u8) {
    let tracked = COPIES.with(|slots| {
        let slot = slots.iter().find(|slot| slot.get() == 0);
        slot.map(|slot| slot.set(ptr as usize)).is_some()
    });
    if !tracked && !ptr.is_null() {
        OVERFLOWED.with(|overflowed| overflowed.set(true));
    }
}

/// `untrack_copy` forgets `ptr` and reports whether it was a tracked marker-sized block.
fn untrack_copy(ptr: *mut u8, layout: Layout) -> bool {
    let tracked = |slot: &&Cell<usize>| slot.get() == ptr as usize;
    let found = COPIES.with(|slots| slots.iter().find(tracked).map(|slot| slot.set(0)));
    found.is_some() && layout.size() == MARKER.len()
}

/// `secret_string` builds a marker string whose buffer holds exactly the marker's bytes and
/// records that buffer for the scanner, which reads it besides the tracked copies.
pub fn secret_string() -> String {
    let mut text = String::with_capacity(MARKER.len());
    text.push_str(MARKER);
    SECRET.with(|secret| secret.set(text.as_ptr() as usize));
    text
}

/// `Armed` disarms the scanner when dropped, so a panicking run cannot leave it armed.
struct Armed;

impl Drop for Armed {
    fn drop(&mut self) {
        ARMED.with(|armed| armed.set(false));
        SECRET.with(|secret| secret.set(0));
        COPIES.with(|slots| slots.iter().for_each(|slot| slot.set(0)));
    }
}

/// `frees_unwiped_secret` runs `run` with the scanner armed and reports whether the secret's buffer,
/// or a marker-sized block allocated during `run`, was freed still holding the marker. It panics
/// when more marker-sized blocks were live at once than the scanner tracks.
pub fn frees_unwiped_secret(run: impl FnOnce()) -> bool {
    LEAKED.with(|leaked| leaked.set(false));
    OVERFLOWED.with(|overflowed| overflowed.set(false));
    ARMED.with(|armed| armed.set(true));
    let armed = Armed;
    run();
    drop(armed);
    assert!(
        !OVERFLOWED.with(Cell::get),
        "the scan ran out of copy slots, so a block went unscanned"
    );
    LEAKED.with(Cell::get)
}

/// `holds_live_copy` reports, during an armed run, whether a marker-sized block allocated in the
/// run is still live and holds the marker, as a copy kept after its owner was done does.
pub fn holds_live_copy() -> bool {
    COPIES.with(|slots| {
        slots.iter().any(|slot| {
            let ptr = slot.get() as *const u8;
            // SAFETY: A tracked block is live, `MARKER.len()` bytes long and started zeroed, so
            // all its bytes are initialized, and no reference to it is active during this read.
            !ptr.is_null()
                && unsafe { std::slice::from_raw_parts(ptr, MARKER.len()) } == MARKER.as_bytes()
        })
    })
}
