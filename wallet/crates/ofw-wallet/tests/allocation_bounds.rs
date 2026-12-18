//! These tests check that oversized label fields fail before the parser copies or decodes a field.
//!
//! A counting allocator records the largest single allocation on the test thread and counts the
//! allocations of at least [`LARGE_BYTES`]. A field that passes its length cap first never needs
//! an allocation near the size of the field.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use ofw_wallet::{Bip329Type, LabelStore, WalletNetwork};

const TXID: &str = "4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b";
const NET: WalletNetwork = WalletNetwork::Main;

/// Largest allocation a refused oversized field may cause, far below the field sizes below.
const ALLOCATION_LIMIT: usize = 64 * 1024;

/// Size of each oversized field, sixteen times the allocation limit.
const FIELD_BYTES: usize = 1 << 20;

/// Size of an oversized label inside one JSON line, below the 512 KiB line cap.
const IMPORT_LABEL_BYTES: usize = 400 * 1024;

/// Smallest allocation that counts as a copy of the oversized import label.
const LARGE_BYTES: usize = 300 * 1024;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
    static LARGE: Cell<usize> = const { Cell::new(0) };
}

fn note(size: usize) {
    if ARMED.try_with(Cell::get).unwrap_or(false) {
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(size)));
        if size >= LARGE_BYTES {
            let _ = LARGE.try_with(|large| large.set(large.get() + 1));
        }
    }
}

/// This forwards every call to the system allocator and notes each requested size.
struct PeakAllocator;

// SAFETY: each method forwards its arguments unchanged to `System`. `note` touches only
// thread-local `Cell`s with const initializers, which never allocate and need no destructor.
unsafe impl GlobalAlloc for PeakAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        // SAFETY: the caller upholds the `GlobalAlloc::alloc` contract, which `System` needs.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from `System` through this allocator with the same `layout`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note(new_size);
        // SAFETY: `ptr` came from `System` with `layout`, and the caller upholds the rules.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: PeakAllocator = PeakAllocator;

/// Runs `work` and returns its largest single allocation and its count of large allocations.
fn measure(work: impl FnOnce()) -> (usize, usize) {
    PEAK.with(|peak| peak.set(0));
    LARGE.with(|large| large.set(0));
    ARMED.with(|armed| armed.set(true));
    work();
    ARMED.with(|armed| armed.set(false));
    (PEAK.with(Cell::get), LARGE.with(Cell::get))
}

#[test]
fn oversized_references_fail_before_a_copy_or_decode() {
    let mut store = LabelStore::new(NET);
    let hex = "aa".repeat(FIELD_BYTES / 2);
    for record_type in [
        Bip329Type::Tx,
        Bip329Type::Addr,
        Bip329Type::Pubkey,
        Bip329Type::Output,
        Bip329Type::Xpub,
    ] {
        let (peak, _) = measure(|| {
            assert!(store.set_label(record_type, &hex, None, "x").is_err());
            assert!(store.get(record_type, &hex, None).is_none());
        });
        assert!(peak < ALLOCATION_LIMIT, "{record_type:?} allocated {peak}");
    }
}

#[test]
fn oversized_lookup_origins_fail_before_a_copy() {
    let store = LabelStore::new(NET);
    let origin = format!("tr([11111111{}])", "/1".repeat(FIELD_BYTES / 2));
    let (peak, _) = measure(|| {
        assert_eq!(store.label_for(Bip329Type::Tx, TXID, Some(&origin)), None);
        assert!(store.get(Bip329Type::Tx, TXID, Some(&origin)).is_none());
    });
    assert!(peak < ALLOCATION_LIMIT, "lookup allocated {peak}");
}

#[test]
fn an_oversized_import_label_is_refused_without_a_second_copy() {
    let label = "a".repeat(IMPORT_LABEL_BYTES);
    let line = format!(r#"{{"type":"tx","ref":"{TXID}","label":"{label}"}}"#);
    let mut store = LabelStore::new(NET);
    let (_, large) = measure(|| assert!(store.import_jsonl(&line).is_err()));
    // The JSON parser makes the only large copy when it decodes the string.
    assert!(large <= 1, "import made {large} large allocations");
}
