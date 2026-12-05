# signer-desktop

`signer-desktop` runs the OpenFROST core in a terminal, for development and tests.
**Never use it for real funds.** A share on the same computer as the Frostsnap app weakens the
threshold, because that computer then holds a share and also draws the screen that should check the
app's requests. Every screen starts with the line "This is a development signer. Never use it for
real funds."

It is also the smallest complete signer built on [`signer-core`](../signer-core), so it shows a
manufacturer what a signer needs around the core: a link, a screen and a state directory.

## Running

Make a signer with this command. It asks you to choose a device password and type it again.

```sh
cargo run -p signer-desktop -- --new
```

The signer prints the serial port it opened and its device id, then waits for the app.

```text
Serial port for the app: /dev/ttys007
Signer 034d44fb…73b2 is waiting for the app.
```

Start the same signer again with `cargo run -p signer-desktop`. It asks for its device password,
and allows 3 tries. Erase it with `cargo run -p signer-desktop -- --erase`, which asks you to type
`yes` and needs no device password. Each command takes `--state <dir>` to use another state
directory in place of `~/.openfrost-dev/default`.

Prompts appear in the terminal. You answer them by typing `yes` or `no`, or a backup as `#1`
followed by its 25 words. Anything typed before a prompt appears is dropped.

## App

The Frostsnap app can't reach the desktop signer. The app opens only USB serial ports, and the
desktop signer's port is a pseudo-terminal. The smoke test drives the signer with the app's own
`UsbSerialManager` in its place, and opens the pseudo-terminal as a file.

```sh
cargo test -p signer-desktop --test smoke
```

The laptop and Pi signers remain available for signet experiments with the forked app, as
[doc/try-it.md](../../doc/try-it.md) explains.

## Internals

[doc/modules/signer-desktop.md](../../doc/modules/signer-desktop.md) describes the modules and
how the signer behaves after an erase.

The Pi and laptop signers are parked, with no more work planned, and neither is recommended for
real funds. [Phone signers](../../doc/design/phone-signer.md) are the planned reference signers.
