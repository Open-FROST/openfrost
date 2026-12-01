# Decisions

## 1. Prompts answer through `poll`, not a return value

A blocking prompt can't see a `Cancel` from the app, which the protocol says must dismiss it.
Each `SignerUi` method shows a screen and returns. Answers come back through `poll`, and the
session keeps reading the app meanwhile. Same shape as Frostsnap firmware (`set_workflow`, then
`ui.poll`).

## 2. One sealed log file, rewritten whole

A log of separately sealed records, cut short between two records, would load part of the
signer's state without noticing. Rewriting one sealed file atomically on each append costs a few
KB per write and makes any truncation fail to open.

## 3. A password check in the header

Argon2id's output is 64 bytes: 32 for the sealing key, 32 kept in the header as a check. A wrong
device password then reads as "wrong password", and a damaged `secret` file as "damaged". Anyone
with the header could test passwords against the sealed secret anyway, so the check gives away
nothing more.

## 4. The device keypair from the device PRF

Frostsnap firmware derives its keypair from an eFuse HMAC key and a random seed in its header.
Here one random `DeviceSecret` replaces both eFuse keys, and the keypair is
`prf_domain("openfrost-device-keypair", [])`. A new secret on every erase means a new device id.

## 5. Fresh nonce streams wait for upstream (frostsnap#694)

The design called for a fresh nonce stream at every start. `frostsnap_core` gives a signer no way
to do it: the app names streams and never drops one it has cached. Rather than change the
protocol here, 2a keeps nonce slots on disk like the firmware, documents the rollback risk, and
pins it with ignored tests.

## 6. Dependencies optimised in dev builds

As in frostsnap's own workspace. Unoptimised, keygen's fingerprint grinding and Argon2id at
64 MiB make the tests take minutes.

## 7. The development signer's smoke test opens the pty as a file

`serialport` can't open a pseudo-terminal on macOS. The smoke test keeps the pty, the session and
the app's `UsbSerialManager` real, and opens the pty's path as a plain file on the app's side.

## 8. One signer per state directory

Two processes on one state directory would each cache the nonce slots and sign from the same
nonces. `StateDir` holds an exclusive `flock` on the directory itself for as long as anything
can write to it, from the moment it is made, and refuses a second opener. (It was on the
`header` until 2b; a lock on a file can't protect a directory whose file is missing.)

## 9. Nonces a slice at a time

Like the firmware, the signer makes a few nonces per `poll`, between messages, so a large request can't
stop the session hearing the app, and `Cancel` drops the work.

## 10. Nostr: show the hash that is signed

`frostsnap_core` signs a Nostr event's `hash_bytes`. The fields it is hashed from are private, so
the signer can't check the content against it. The signer refuses a request whose `id` isn't
that hash, shows the id, and labels the content as the app's description.

## 11. State bound to the board, with its own check

On a Pi the sealing key mixes in the board's serial number (`Binding`), so a card copied into
another board won't open. The header keeps a board check beside the password check, so that case
reads as "this card belongs to another board" (put it back) and not as a wrong password or a
damaged file. The serial isn't secret (the USB serial number carries it): this stops a card that
is moved or cloned by mistake, not someone who controls the other board's kernel. The header
format went to version 2; development state from 2a must be made again.

## 12. The Pi's hardware behind two small traits

`Display` shows a whole frame; `Buttons` says what is down now. Everything above them (debounce,
holds, pickers, every screen) runs on a host in tests with a fake hand and clock. Screens are
drawn into a framebuffer, so the tests compare each screen with a PNG, and the display driver
sends only the rows that changed. Drivers: `mipidsi` (as Frostsnap firmware uses) over spidev,
and the GPIO character device, both through `linux-embedded-hal`: the kernel's standard
interfaces, no root and no register access.

## 13. Hold A to confirm, and read to the end first

Frostsnap's hold-to-confirm, on a button: 2 seconds, 6 to erase. A prompt longer than the screen
counts a hold only once it has been scrolled to its end, so no output or fee goes unseen. A
button already down when a screen appears is ignored until it is let go.

## 14. Start again after an erase

After an erase the process exits and systemd starts it again, as a new signer, as Frostsnap
devices restart. The same restart follows an error, once the user has seen it. No state carries
over in memory.

## 15. The network is the user's call

Dan (2026-12-01): users judge their own threat and turn network access off themselves, so the
signer doesn't refuse to run with a network up. Setup still turns Wi-Fi and Bluetooth off by
default, and the signer's own process is sandboxed with no network sockets.

## 16. A frame that doesn't get through starts the session over

A link that can't deliver a frame whole (no host, a hang-up, or a host that stops reading for 2
seconds) returns `TimedOut`. The session goes back to waiting for the app's magic bytes and sends
nothing meanwhile, as it does when an incoming frame loses its framing. Carrying on would write
the next frame onto the end of half a frame.

## 17. The Pi signer's memory is locked

On a Pi the SD card is the attacker's prize, and swap or a core dump would put the device
password, keys or a backup on it unencrypted. The signer locks all its memory (`mlockall`) and
turns off core dumps; its systemd unit allows the lock. If the lock fails, it doesn't start.
