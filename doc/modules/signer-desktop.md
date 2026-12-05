# signer-desktop

`signer-desktop` is a development signer that runs in a terminal. **Never use it for real funds.** A
share on the same computer as the Frostsnap app weakens the threshold, because that computer then
holds a share and also draws the screen that should check the app's requests. Every screen starts
with the line "This is a development signer. Never use it for real funds."

## Usage

```text
signer-desktop [--state <dir>] [--new | --erase]
```

- `--new` makes a signer in the state directory (default `~/.openfrost-dev/default`), asking for a
  device password twice. Without it, the signer asks for its device password (3 tries).
- `--erase` erases the state directory without unlocking it, after a typed `yes`.
- It opens a pseudo-terminal in raw mode and prints its path. The smoke test's stand-in for the
  app talks to the signer through the pseudo-terminal.
- Prompts are answered by typing `yes`, `no`, or a backup (`#1 WORD WORD …`). Anything typed
  before a prompt appears is dropped.
- A second signer-desktop on the same state directory is refused.
- After an erase over the protocol, it asks for a device password for a new signer. The new
  signer, with a new device id, takes over the same pseudo-terminal.

## Modules

| Module           | Purpose                                                                     |
| ---------------- | --------------------------------------------------------------------------- |
| `pty.rs`         | The pseudo-terminal, as a `Transport`                                       |
| `terminal_ui.rs` | `TerminalUi`, the `SignerUi` for a terminal, which prints app text inert    |
| `lines.rs`       | `Lines`, the typed input, which a new prompt empties, half a line included  |
| `args.rs`        | The command line                                                            |

## Limitation

The Frostsnap app can't use the desktop signer. The app lists only USB serial ports, and a
pseudo-terminal isn't a USB serial port. On macOS the `serialport` library can't open a
pseudo-terminal either. The smoke test drives the signer with the app's `UsbSerialManager`, and
opens the pseudo-terminal as a file. The laptop and Pi experiments are parked, and neither signer
is recommended for real funds.
