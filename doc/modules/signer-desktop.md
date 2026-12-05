# signer-desktop

`signer-desktop` is a development signer that runs in a terminal. **Never use it for real funds.** A
share on the same computer as the Frostsnap app weakens the threshold. That computer then holds a
share and also draws the screen that should check the app's requests. Every screen starts with the
line "This is a development signer. Never use it for real funds."

## Usage

```text
signer-desktop [--state <dir>] [--new | --erase]
```

- `--new` makes a signer in the state directory (default `~/.openfrost-dev/default`) and asks for
  a device password twice. Without `--new`, the signer asks for its device password and allows 3
  tries.
- `--erase` asks the user to type `yes`, then erases the state directory without an unlock.
- The signer opens a pseudo-terminal in raw mode and prints its path. The smoke test's stand-in
  for the app talks to the signer through the pseudo-terminal.
- The user answers a prompt by typing `yes`, `no`, or a backup (`#1 WORD WORD …`). The signer
  drops anything typed before a prompt appears.
- `StateDir` refuses a second signer-desktop on the same state directory.
- After an erase over the protocol, the signer asks for a device password for a new signer. The
  new signer gets a new device id and uses the same pseudo-terminal.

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
opens the pseudo-terminal as a file.
