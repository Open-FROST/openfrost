# ofw-secret

This page covers the wallet's secret-buffer crate in `wallet/crates/ofw-secret`. The crate holds
secret bytes in fixed-capacity buffers that wipe their memory on clear and drop. It depends only
on `ofw-os` and forbids unsafe code.

## Wipe

Wiping memory reliably needs volatile writes so the compiler keeps the zeroing even when a buffer
is about to be dropped. Because `ofw-os` is the one wallet crate that may use `unsafe` code, the
volatile wipe lives in `wallet/crates/ofw-os/src/wipe.rs`. `ofw-secret` re-exports the safe
function as `ofw_secret::wipe`.

- `wipe` writes zero to every byte of a mutable slice with `core::ptr::write_volatile`, then runs
  `core::sync::atomic::compiler_fence(Ordering::SeqCst)`.
- Every pointer comes from the exclusive `&mut [u8]` slice, so each write targets one live,
  aligned byte and leaves that byte initialized.

## Buffer

`Secret` holds a boxed byte slice allocated once at creation, with a fixed capacity and a current
length.

- **Allocation.** `Secret::try_with_capacity`, `Secret::with_capacity`, `Secret::from_bytes` and
  `Secret::zeroed` allocate the backing slice once and never reallocate. So stale copies aren't
  left behind in freed heap blocks. `Secret::zeroed` starts full of zero bytes, for callers that
  write in place.
- **Writes.** `Secret::push`, `Secret::push_bytes` and `std::io::Write` append bytes up to the
  fixed capacity. `push_bytes`, `write` and `write_all` refuse an input larger than the remaining
  room without writing partial bytes, returning `CapacityError` or `ErrorKind::WriteZero`.
  `write_fmt` writes each piece in turn, so a refused piece leaves the earlier pieces in the
  buffer. `CapacityError` carries no byte counts, so printing the error leaks no secret length.
- **Reading.** `Secret::as_bytes` exposes the populated prefix as `&[u8]` for encoders and streams.
  `Secret::as_mut_bytes` lends the same bytes for changes in place. The buffer stays where it is,
  so the wipe still covers each byte written through the loan.
- **Clearing.** `Secret::clear` wipes every byte of the backing slice with `wipe` and resets the
  length to zero. `Drop` calls `clear` before Rust deallocates the boxed slice.
- **Redaction.** `Secret` implements no `Clone`, `Copy` or `Display`, so the type formats no
  secret text into a log. `Secret`'s `Debug` implementation prints only `Secret(..)`. A caller who
  copies the bytes from `as_bytes` must wipe the copy.
- **Comparison.** `Secret` implements no `PartialEq`, so the type offers no comparison. A caller
  that compares the bytes from `Secret::as_bytes` chooses the comparison. No production wallet
  code compares secrets yet, and the crate has no constant-time comparison.

## Test hook

The `drop-hook` feature is for tests only. It adds `Secret::record_on_drop`, `DropHook`,
`DropSnapshot` and the `watch` module (`watch::watch`, `watch::take` and `watch::Wiped`). Other
wallet crates use `watch` in unit tests to check that a `Secret`'s own drop wipes each buffer they
hold. `ofw-codec` checks the base64 encoder block. `ofw-http` checks joined credentials, replaced
`Authorization` values and the request head. `ofw-raster` checks coverage buffers, and `ofw-font`
checks glyph runs.

- **Snapshot.** The drop wipes the buffer first, then saves the whole backing slice in a
  `DropSnapshot`. Dropping a `DropSnapshot` wipes only the snapshot's own copy. The snapshot
  can't repair a `Secret` that drops without a wipe. Only in unit tests, `watch` keeps a copy
  from before the drop in a `Secret`.
- **Scope.** A crate enables the feature in `[dev-dependencies]` only. The wallet's workspace
  uses resolver 2, so a normal build resolves its features apart from the features of
  dev-dependencies. `wallet/check.sh` checks feature names (`-f '{f}'`) over normal and build
  edges, ignoring checkout paths. It checks every feature of every other member, plus the default
  features of `ofw-secret`. When `drop-hook` appears, the script prints the package names and
  fails.
- **Builds.** A build that asks for the feature by hand, such as `cargo build --all-features` in
  `wallet/`, gets the hook. The drop snapshot holds the buffer after the wipe, and only unit tests
  call `watch`. A shipped build must never enable the feature. `check.sh` runs Clippy and rustdoc
  with default features first, denying warnings. Code or doc links that depend on `drop-hook`
  outside tests fail that step. `check.sh` then runs Clippy, the tests and rustdoc with every
  feature, and those builds never ship.
- **Workspaces.** The check covers the wallet's workspace only. Another workspace that takes a
  wallet crate by path skips dev-dependencies, so the feature stays off unless that manifest asks
  for the feature. The fuzz workspace asks for no feature. The signers' workspace needs the same
  check once it depends on any wallet crate.
- **Cost.** With the feature off, `Secret` has no hook field and its drop has no hook code. This
  crate's own unit tests have the hook whatever the feature says.

## Limits

Volatile zeroing wipes the heap buffer owned by `Secret`. It doesn't control bytes the caller
already placed in a plain `String`. It also doesn't control copies left in CPU registers, stack
frames or kernel socket buffers, or pages swapped to disk. `Secret::push` builds no array of its
own, though the compiler may still keep the byte in a register or a stack slot.
`ofw_codec::base64::encode_into` passes each group of symbols through a `Secret`. No value the
encoder returns holds the word built from each group of three input bytes. The compiler may still
keep that word in a register or a stack slot, which nothing wipes.

A buffer's capacity is the secret's length in most uses. On a failed allocation,
`try_with_capacity` returns `CapacityError` while `with_capacity`, `from_bytes` and `zeroed` panic
with a fixed message. No error or panic reports the size. A heap trace still shows a secret's
length, though never its bytes.

## Tests

- `wallet/crates/ofw-os/tests/wipe.rs` checks that `wipe` zeroes slices of varied lengths, empty
  slices and subslices without disturbing surrounding bytes.
- The wipe tests check which bytes become zero. A safe test can't see whether the compiler drops a
  store before a free, so `wipe` uses volatile writes and a compiler fence.
- Unit tests in `wallet/crates/ofw-secret/src/lib.rs` check that `Debug` prints `Secret(..)` only
  and that `clear` wipes the whole backing slice. They check that `Drop` wipes the whole backing
  slice both on normal drop and during panic unwinding. The drop hook observes the drop wipe before
  Rust frees the boxed slice. The tests fill the bytes past the stored length with a
  marker first, so a wipe of the stored bytes alone fails those tests. They also check that the
  buffer's address never moves on writes, on writes in place or after `clear`. They check that a
  zeroed buffer starts full and that zero-capacity buffers reject writes. Other unit tests check
  that overflowing writes leave the backing buffer intact and overflowing capacities report no byte
  count. Another unit test checks that dropping a `DropSnapshot` wipes its bytes.
- Unit tests in `wallet/crates/ofw-secret/src/watch.rs` check that `watch` keeps pre-drop bytes in
  a `Secret` and records zeros after drop. They also check that dropping `Wiped` wipes its `Secret`
  copy.
- `compile_fail` doctests on `Secret` fail `cargo test` if `Secret` gains `Clone`, `Display` or
  `PartialEq`.
- `wallet/crates/ofw-secret/tests/secret.rs` exercises the public API, including `from_bytes` on
  empty and non-empty inputs, and checks that `Secret` is `Send` and `Sync`.
- No test makes the allocator fail, so the failed-allocation branches for `Secret`'s
  `CapacityError` and `encode_into`'s `ErrorKind::OutOfMemory` have no test.
