# ofw-camera

The wallet reads animated QR replies from offline signers through
`wallet/crates/ofw-camera`. The macOS backend uses AVFoundation. The frame buffer and scanner
also build without a camera backend. They depend on [ofw-secret](ofw-secret.md) for wiping
and [ofw-qr](ofw-qr.md) for QR detection and UR decoding.

## Opening a camera

1. Call `devices()` for the current video devices. Show the localized name and position.
   Select by opaque ID because two cameras can share a name. Discovery uses macOS 10.15 or
   later. Discovery includes Desk View when both the SDK and runtime support macOS 13
   or later. It uses the dedicated Continuity Camera type when both support macOS 14
   or later. Otherwise it uses the original external camera type.
   The list examines at most 64 entries. It skips malformed entries and empty IDs or
   names. Each string may contain up to 1,024 UTF-8 bytes. Startup enforces the same ID limit.
   A disconnected device may disappear between discovery and startup.
2. Read `authorization()`. It returns `NotDetermined`, `Restricted`, `Denied` or `Authorized`.
   Discovery and status checks never create a capture input.
3. Call `request_access()` only after the user asks. For an undecided permission, this starts
   the system prompt and returns `NotDetermined`. Poll `authorization()` for the decision.
   The host app needs a nonempty `NSCameraUsageDescription` in its Info.plist. A missing
   or blank description returns `Error::MissingUsageDescription` before requesting access
   or opening a session, even if the host already has a grant.
4. On a worker thread, call `Capture::start(&device.id)`. With no grant this returns
   `Error::Permission` carrying the current status. The backend checks again before creating
   the input, because creation can trigger a system prompt. If this check fails, the error
   carries the permission seen at that point. If the pixel buffer cannot be reserved,
   `Frames::new()` and `Capture::start` return `Error::Allocation` before the session
   opens. Other setup failures, such as a missing
   camera or unsupported format, return `Error::Unavailable`.
5. Keep the session on that thread. Clone `capture.frames()` to give a reader on another
   thread access to the same slot. Call `capture.stop()` or drop the session on success,
   cancellation or timeout. Startup and stop can block. The caller sets its own timeout if
   delivery stalls.

## Scanning one reply

Call `scanner.scan(&frames)` on a `Scanner::new()` as frames arrive. Each poll consumes at
most one frame. The scanner tries the distinct codes found in that frame in reader order.
It skips codes that `UrDecoder` rejects. An empty poll or an unfinished scan returns `None`.

The send view can read `scanner.state()` and `scanner.progress()`.

| State | Behavior |
| --- | --- |
| `Idle` | Wait for a valid part. A complete standalone reply can finish the scan here. |
| `Collecting` | Give multipart progress priority over standalone replies. Allow a standalone reply after eight frames without progress. |
| `Complete` | Return the typed payload once. Discard later frames until reset. |

While collecting, each consumed frame counts once, even a blank frame or a frame with
several codes. An empty poll does not count. A change in the number of solved or total
fragments restarts the wait, even if the displayed percentage stays the same. Repeated
parts leave the wait running. On the eighth stalled frame or later, the first standalone
reply that differs from the previous reply can finish the scan. This includes a one-fragment
multipart code such as `1-1`. A new solved fragment or multipart completion in that same
frame takes priority in either order. A standalone reply that takes over counts as one part.

`parts_seen` counts accepted sightings, including repeated multipart parts. The percentage
uses solved fragments divided by the total and reaches 100 on completion. Invalid parts
leave an active scan intact. A decoder switch after enough distinct foreign parts can
lower the estimate. Failed reassembly clears both counters and returns to `Idle`.

`scanner.reset()` clears progress and the decoder, returns to `Idle` and discards a pending
frame from the last slot if available. The scanner retains a fingerprint of the last
delivered type and payload. Repeated replies cannot complete the next scan until a different
reply has completed, even if the same QR stays in view or the fragmentation changes.
Creating a new scanner starts with no remembered reply. The caller still needs to check
the UR type, payload and exchange. Duplicate suppression alone cannot validate a reply.

## Frame lifetime and limits

The session tries 1280 × 720, 1920 × 1080 and 640 × 480 in that order. For each supported
preset it checks whether the connected output offers full-range bi-planar 4:2:0 (`420f`).
It uses the first match and discards late frames. The delegate checks the CoreVideo type,
planar layout, format, plane count and luma dimensions. Only plane zero's checked height
times stride bounds the address range, even when the planes are separate allocations.
The delegate holds a read lock on the pixel buffer during delivery and releases it on
every exit.

| Input | Limit |
| --- | --- |
| Width and height | 1 to 1,920 pixels each |
| Area | 2,073,600 pixels |
| Luma row stride | Width through 4,096 bytes |
| Available bytes | At least `stride * (height - 1) + width` |

The bounds apply before the first pixel read. Only visible bytes in plane zero enter the
packed buffer. The limits keep the QR reader on its borrowed grayscale path. A producer
that finds the slot busy drops the incoming frame. Otherwise it wipes any pending image
and replaces it. The slot holds a single fixed-capacity `Secret`. A guard wipes the used
bytes when the read ends, including on unwind. Dropping the last handle wipes the full
allocation. `Frames::offer` applies the same checks to borrowed in-memory input. Its caller
owns the source bytes.

The crate never saves frames. It wipes the QR byte strings returned by the reader, including
unused candidates. The QR reader wipes its summed-area table, both binary masks and any
downsampled image on drop. The OS owns its sample buffers. The UR decoder owns its
fragment data. The caller owns the completed payload.

## Native boundary

The Objective-C helpers in `ofw-mac` are private. This crate keeps a small local bridge for
native messages, runtime class registration and exception handling. The bridge uses automatic
reference counting with exception cleanup and local autorelease pools. A single registered
delegate class serves separate per-session delegates and serial queues. Rust callbacks catch
unwinding panics before returning to Objective-C.

The session holds the frame allocation until shutdown finishes. Stop detaches the delegate,
stops the session and clears the callback context on the serial queue. That waits for any
in-flight use of the borrowed pointer. Failed starts follow the same cleanup path.

## Tests

From `wallet/`, run `cargo test --offline --locked -p ofw-camera`. The default tests use
synthetic inputs. The animation test draws QR symbols from the shared encoder, drops the
first frame and recovers the payload from later fountain parts. It also checks that a stale
frame after reset cannot block a new static reply.

On macOS the same command builds and runs two native tests. `tests/bridge.m` checks
separate luma planes, invalid image types, device listing and preset fallback.
`tests/delegate.m` sends synthetic samples through the registered delegate on a serial
queue. It checks the luma bytes and rejects video-range samples and late deliveries.
Neither test opens a camera or prompts for access.

For a live test on macOS, connect a camera and grant access to the test host first.
`OFW_CAMERA_TEST=1 cargo test --offline --locked -p ofw-camera --test hardware` opens the
first camera, waits up to ten seconds for a frame, then stops. The standalone test executable
includes its own usage string. It never requests permission.
