# ofw-serial

[`ofw-serial`](../../wallet/crates/ofw-serial/) discovers USB serial ports and transfers bytes on
macOS and Linux. The caller supplies message framing, signer identification and the protocol.
This crate has one dependency, the wallet's pinned `libc`.

## Finding a signer

`list_ports()` returns a path-sorted snapshot with one `PortInfo` per USB callout path. Each
entry has a `path`, `vendor_id` and `product_id`. The `serial_number` and `product_name` fields
are optional. A missing or invalid USB id skips that device. Missing or malformed descriptive
text leaves the corresponding optional field empty.

`list_signer_ports()` keeps entries where `PortInfo::is_known_signer()` recognizes the pair of
USB ids. The initial table contains Frostsnap's `0x303a` vendor and `0x1001` product. A device
can claim these values. The wallet still needs to establish the signer's identity after opening it.

[Signer Protocol v1](../protocol.md#discovery) also describes a product name match for the
Frostsnap app. A third-party device with its own ids and the exact name `FROST Signer` can
appear in `list_ports()`. The wallet's [phase 3](../roadmap.md) filter selects only the known
id pair, so `list_signer_ports()` skips that device.

- On macOS the crate matches IOKit's `IOSerialBSDClient` services and reads `IOCalloutDevice`.
  It accepts a single `/dev/cu.*` component with a nonempty suffix. It walks the service plane
  to the first `IOUSBHostDevice` or `IOUSBDevice` ancestor. There it reads `idVendor`,
  `idProduct`, `USB Serial Number` and `USB Product Name`. It checks CoreFoundation types
  before conversion. The matching call consumes the dictionary. Each other owned object has a
  guard that releases it on every return path. A successful match with no iterator returns
  an empty list. A missing parent ends that walk. Other parent lookup failures return
  `Error::Registry` with the IOKit status and discard the partial list.
  If the iterator becomes invalid, the scan discards any partial list and
  returns `Error::ScanInvalidated`. The caller can start a new scan.
- On Linux the crate scans `/sys/class/tty` for `ttyACM` or `ttyUSB` followed by one to ten
  decimal digits. It follows the `device` link and stops at the first node in the USB subsystem.
  For an interface with `bInterfaceNumber`, only its immediate parent can supply the ids.
  It reads both four-digit hex ids and optional `product` and `serial` text through one open
  directory. A missing node or a changed tty link skips the entry. A directory enumeration
  error or a hard I/O error during inspection fails the whole scan. The device node uses
  the same tty name under `/dev`.
- A scan accepts at most 4,096 registry clients or tty directory entries and walks at most 32
  levels per device. A longer listing returns `Error::ScanLimit`. Descriptor strings and macOS
  callout paths must fit 255 UTF-8 bytes and contain no control characters. A sysfs read allows
  one trailing line feed and one extra byte to detect overflow. Truncated fields are discarded.

## Opening and transferring bytes

`open(path)` takes an absolute terminal path and returns a `Port`. The system opens it
nonblocking with `O_NOCTTY`, `O_CLOEXEC` and `O_NOFOLLOW`. An advisory lock also protects
against a second wallet open on terminals that accept `TIOCEXCL` without enforcing it.
The port retries each setup or release operation up to eight times on interruption.
Each initial open attempt makes one native `open` call so this limit covers opening the device.
A ninth consecutive interruption ends setup with `Error::Io` or counts as a failed release.
Exclusive access leaves existing handles open.

On drop, including after a setup error, the port requests release of exclusivity with
`TIOCNXCL`. It retries interruptions and closes its descriptor even if release fails.
`Port::release_failures()` counts failed releases across the process. Another open descriptor
can keep the device exclusive after a failure.

On Linux the port reads the active line discipline with `TIOCGETD` before changing the terminal.
It accepts only `N_TTY`. Other disciplines, including `N_NULL`, give `Error::SettingsRejected`.
The port never switches disciplines. `TIOCSETD` can wait indefinitely for output to drain,
even on a nonblocking descriptor.

Linux can hold echoes outside both terminal queues. The kernel may write saved echoes after
open, even for input a previous opener consumed with `ECHO` on, and it promises no limit on
how many. A setup that fails can also release output that a previous opener stopped. The port
still opens and resumes output. The framing layer must tolerate leading noise. Frostsnap resynchronizes
on its magic bytes.

The line uses raw 19,200 baud, eight data bits, no parity and one stop bit. The port disables
software and hardware flow control and hangup on close. It clears input, output and local
flags so a previous opener cannot leave byte conversions or output flushing enabled. It reads
back the flags, both effective speeds, `VMIN` and `VTIME`. An input speed of zero follows
the output speed. A mismatch returns `Error::SettingsRejected`.

On Linux the port requests a local output stop before disabling echo, signal characters and
software flow control. It checks those flags before flushing queued output. An incoming XON
cannot cancel the local stop. If setup fails, the port still attempts to release its stop.

A CDC-ACM device can receive echoes during setup despite a successful `TCOOFF` request.
If input arrives while echo is still enabled, the [Linux CDC-ACM write path](https://codebrowser.dev/linux/linux/drivers/usb/class/cdc-acm.c.html#acm_tty_write)
can submit those bytes without checking the local stop. A later flush cannot recall bytes
already sent, even if open fails. The peer must tolerate noise before the first frame.

Both systems flush queued output before applying the raw settings. After verification,
the port clears both terminal queues and resumes output even after an earlier XOFF.
Bytes received before that last flush can be lost. The port requests DTR and RTS together
once for CDC-ACM. Terminals without modem control can still carry bytes.

`Port::read(&mut buffer, deadline)` and `Port::write(bytes, deadline)` take an absolute
`std::time::Instant` and return the number of bytes transferred in one chunk. Empty slices
return zero immediately. Each read or write transfers at most 256 bytes within the supplied slice.
Advance by the returned count and pass the same deadline for the rest of the message. A write
reports acceptance by the driver. The caller handles acknowledgments.

`poll` waits for readiness. Interrupts and stale readiness retry against the original deadline.
In the last millisecond, the port makes one sleep request of up to 100 microseconds after each empty poll.
If a signal interrupts this sleep, the port checks the original deadline again.
This limits CPU use and can delay noticing a byte until the next attempt. The descriptor stays
nonblocking and the port checks the time again before transferring bytes. Scheduling or driver
work can delay return even for a short transfer.

When a hangup or error arrives with readable bytes, reads return those bytes first. A write
fails immediately on hangup. An expired nonempty operation returns `Error::Timeout`. A missing
device, hangup or EOF gives `Error::Disconnected`. Other errors distinguish a busy device,
an invalid path, a nonterminal, an IOKit registry failure or an underlying I/O error.

## Tests

Synthetic sysfs trees and typed property maps exercise discovery on both hosts. A native scan
checks distinct sorted paths. The test retries an invalidated scan up to twice.
The macOS tests also check CoreFoundation conversion at byte
boundaries. Pseudo-terminal pairs from `openpty` exercise raw binary data, short reads, exclusive
open, reopening after drop, idle and expired deadlines, backpressure and peer closure.
A Linux test stops output and consumes a line with echo on before the next open.
It accepts saved echoes before the first write and checks that the second write arrives cleanly.

The separate [serial discovery fuzz target](../../wallet-tools/fuzz/fuzz_targets/serial_discovery.rs)
checks tty names, macOS callout paths, bounded text and hexadecimal identifiers. The `fuzzing`
feature exposes these parsers without doing any device I/O.
