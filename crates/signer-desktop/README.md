# signer-desktop

`signer-desktop` runs the OpenFROST core in a terminal, for development and tests.
**Never use it for real funds.** A share on the same computer as the Frostsnap app weakens the
threshold. That computer then holds a share and also draws the screen that should check the app's
requests. Every screen starts with the line "This is a development signer. Never use it for real
funds."

`signer-desktop` is the smallest complete signer built on [`signer-core`](../signer-core). It
shows a manufacturer the three parts that a signer needs around the core.

- A link
- A screen
- A state directory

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
and allows 3 tries. Erase the signer with `cargo run -p signer-desktop -- --erase`. That command
asks you to type `yes` and needs no device password. Each command takes `--state <dir>` to use
another state directory in place of `~/.openfrost-dev/default`.

Prompts appear in the terminal. Answer a prompt by typing `yes` or `no`, or a backup as `#1`
followed by its 25 words. The signer drops anything typed before a prompt appears.

## App

The Frostsnap app can't reach the desktop signer. The app opens only USB serial ports, and the
desktop signer's port is a pseudo-terminal. In place of the app, the smoke test drives the signer
with the app's own `UsbSerialManager`. The test opens the pseudo-terminal as a file.

```sh
cargo test -p signer-desktop --test smoke
```

The parked laptop signer has code for the Frostsnap app built from OpenFROST's fork, but nobody
has run the two together yet. [doc/try-it.md](../../doc/try-it.md) describes a first signet trial.

## Internals

[doc/modules/signer-desktop.md](../../doc/modules/signer-desktop.md) describes the modules and
the signer's steps after an erase. [Phone signers](../../doc/design/phone-signer.md) are the
planned reference signers.
