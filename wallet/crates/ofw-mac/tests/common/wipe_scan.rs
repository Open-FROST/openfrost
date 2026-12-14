//! `ScanOnFree` is a global allocator for tests proving that secrets are wiped before release.
//!
//! It runs two checks. The first reads only the buffers `secret_string` registered: each is a
//! live, fully initialized marker string, and the code under test writes only text or the zeros
//! of a wipe into it. When such a buffer is freed, on any thread, the allocator compares it with
//! the marker and drops the registration in the same step. The second check runs while
//! `frees_unwiped_secret` runs: it searches every block freed on any thread for the marker before
//! the block goes back to `System`, which catches a plain copy dropped unwiped. Neither check
//! reads freed memory, and the allocator allocates nothing.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

/// `MARKER` stands in for a typed password.
const MARKER: &str = "ofw-batch-wipe-marker-91c4f";

/// `SLOTS` bounds the registrations live at once across all test threads.
const SLOTS: usize = 128;

/// `PER_THREAD` bounds the registrations one test thread holds, so one test cannot use up the
/// slots its neighbours need. A test that needs more fails, so no secret goes unscanned.
const PER_THREAD: usize = 8;

/// `FREED` marks a slot whose buffer was freed but whose owner has not read its result yet.
const FREED: usize = 1;

/// `REGISTERED` holds each slot's buffer address, `FREED`, or 0 when the slot is free.
static REGISTERED: [AtomicUsize; SLOTS] = [const { AtomicUsize::new(0) }; SLOTS];

/// `LEAKED` records, per slot, that the buffer was freed still holding the marker.
static LEAKED: [AtomicBool; SLOTS] = [const { AtomicBool::new(false) }; SLOTS];

/// `ARMED` makes `dealloc` search each freed block for the marker while a run is active.
static ARMED: AtomicBool = AtomicBool::new(false);

/// `STRAY_HITS` counts the freed blocks that held the marker during the active run.
static STRAY_HITS: AtomicUsize = AtomicUsize::new(0);

/// `RUNS` lets one run at a time arm the search, so every hit belongs to the run that saw it.
static RUNS: Mutex<()> = Mutex::new(());

extern "C" {
    /// `memmem` finds `little` in `big`, reading both as `unsigned char`.
    fn memmem(
        big: *const c_void,
        big_len: usize,
        little: *const c_void,
        little_len: usize,
    ) -> *mut c_void;
}

thread_local! {
    /// `MINE` holds, plus one, the slots this thread registered and has not released.
    static MINE: [Cell<usize>; PER_THREAD] = const { [const { Cell::new(0) }; PER_THREAD] };
    /// `IN_RUN` has a bit set for each entry of `MINE` registered during the current run.
    static IN_RUN: Cell<u8> = const { Cell::new(0) };
}

struct ScanOnFree;

// SAFETY: Every call forwards to `System` unchanged; `dealloc` reads a block only before it
// frees it, as a registered, fully initialized secret buffer or through C's `memmem`.
unsafe impl GlobalAlloc for ScanOnFree {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: `layout` comes from the caller unchanged, as `GlobalAlloc::alloc` requires.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if layout.size() == MARKER.len() {
            // SAFETY: `ptr` is live until `System.dealloc` below and `layout` is its layout.
            unsafe { scan_registered(ptr) };
        }
        if ARMED.load(Ordering::Acquire) {
            // SAFETY: `ptr` is live for `layout.size()` bytes until `System.dealloc` below.
            unsafe { scan_freed_block(ptr, layout.size()) };
        }
        // SAFETY: `ptr` and `layout` come from a matching `alloc` call on `System`.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: ScanOnFree = ScanOnFree;

/// `scan_registered` compares `ptr` with the marker when it is a registered buffer, and marks its
/// slot freed.
///
/// # Safety
///
/// `ptr` must point to a live block of `MARKER.len()` bytes that is about to be freed.
unsafe fn scan_registered(ptr: *mut u8) {
    let addr = ptr as usize;
    for (slot, leaked) in REGISTERED.iter().zip(&LEAKED) {
        if slot.load(Ordering::Acquire) != addr {
            continue;
        }
        // SAFETY: `secret_string` filled this registered buffer with all `MARKER.len()` bytes,
        // the code under test writes only initialized bytes into it, and the caller frees it
        // only after this read, so no other reference to it is active.
        let block = unsafe { std::slice::from_raw_parts(ptr, MARKER.len()) };
        leaked.store(block == MARKER.as_bytes(), Ordering::Release);
        slot.store(FREED, Ordering::Release);
        return;
    }
}

/// `scan_freed_block` counts a hit when the block at `ptr` holds the marker anywhere.
///
/// # Safety
///
/// `ptr` must point to a live block of `len` bytes that is about to be freed.
unsafe fn scan_freed_block(ptr: *mut u8, len: usize) {
    if len < MARKER.len() {
        return;
    }
    // SAFETY: The caller owns the block for `len` bytes and frees it only after this call. C reads
    // each byte as `unsigned char`, which gives an unspecified value, not undefined behavior, for
    // padding or spare capacity Rust left uninitialized, and Rust forms no reference to the block.
    let found = unsafe { memmem(ptr.cast(), len, MARKER.as_ptr().cast(), MARKER.len()) };
    if !found.is_null() {
        STRAY_HITS.fetch_add(1, Ordering::AcqRel);
    }
}

/// `Armed` arms the freed-block search and disarms it when dropped, also when a run unwinds.
struct Armed;

impl Armed {
    fn arm() -> Armed {
        STRAY_HITS.store(0, Ordering::Release);
        ARMED.store(true, Ordering::Release);
        Armed
    }
}

impl Drop for Armed {
    fn drop(&mut self) {
        ARMED.store(false, Ordering::Release);
    }
}

/// `secret_string` builds a marker string whose buffer holds exactly the marker's bytes and
/// registers that buffer for the scanner. It panics when no slot is left to register it.
pub fn secret_string() -> String {
    let mut text = String::with_capacity(MARKER.len());
    text.push_str(MARKER);
    let addr = text.as_ptr() as usize;
    let claim = |slot: &AtomicUsize| {
        slot.compare_exchange(0, addr, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    };
    let slot = REGISTERED.iter().position(claim);
    let own = slot.and_then(|idx| MINE.with(|mine| keep_slot(mine, idx)));
    assert!(own.is_some(), "the scan ran out of secret slots");
    text
}

/// `keep_slot` records `idx` as this thread's, or frees it when the thread holds too many.
fn keep_slot(mine: &[Cell<usize>; PER_THREAD], idx: usize) -> Option<()> {
    LEAKED[idx].store(false, Ordering::Release);
    let Some(pos) = mine.iter().position(|cell| cell.get() == 0) else {
        REGISTERED[idx].store(0, Ordering::Release);
        return None;
    };
    mine[pos].set(idx + 1);
    IN_RUN.with(|run| run.set(run.get() | 1 << pos));
    Some(())
}

/// `release_freed` releases this thread's slots whose buffers were freed and reports whether one
/// of them held the marker when freed.
fn release_freed() -> bool {
    MINE.with(|mine| {
        let mut leaked = false;
        for cell in mine.iter().filter(|cell| cell.get() != 0) {
            let idx = cell.get() - 1;
            if REGISTERED[idx].load(Ordering::Acquire) == FREED {
                leaked |= LEAKED[idx].swap(false, Ordering::AcqRel);
                REGISTERED[idx].store(0, Ordering::Release);
                cell.set(0);
            }
        }
        leaked
    })
}

/// `frees_unwiped_secret` runs `run` and reports whether a secret this thread registered, or any
/// block holding the marker, was freed during `run`, on any thread, still holding the marker.
pub fn frees_unwiped_secret(run: impl FnOnce()) -> bool {
    let _one_run = RUNS.lock().unwrap_or_else(PoisonError::into_inner);
    let _ = release_freed();
    IN_RUN.with(|run| run.set(0));
    let armed = Armed::arm();
    run();
    drop(armed);
    let registered = release_freed();
    registered || STRAY_HITS.swap(0, Ordering::AcqRel) > 0
}

/// `secret_is_live` reports, during a run, whether a secret this thread registered in the run is
/// not freed yet, as one a step keeps after it ended is.
pub fn secret_is_live() -> bool {
    let in_run = IN_RUN.with(Cell::get);
    MINE.with(|mine| {
        let live = |(pos, cell): (usize, &Cell<usize>)| {
            let slot = cell.get().checked_sub(1).map(|idx| &REGISTERED[idx]);
            in_run & 1 << pos != 0 && slot.is_some_and(|s| s.load(Ordering::Acquire) > FREED)
        };
        mine.iter().enumerate().any(live)
    })
}
