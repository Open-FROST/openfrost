# signer-desktop

`signer-desktop` is a development signer that runs in a terminal. **Never use it for real
funds.** A share on the same computer as the Frostsnap app defeats the threshold, and every screen
says so.

```text
signer-desktop [--state <dir>] [--new | --erase]
```

- `--new` makes a signer in the state directory (default `~/.openfrost-dev/default`), asking for a
  device password twice. Without it, the signer asks for its device password (3 tries).
- `--erase` erases the state directory without unlocking it, after a typed `yes`.
- It opens a pseudo-terminal in raw mode and prints its path. The app talks to the signer there.
- Prompts are answered by typing `yes`, `no`, or a backup (`#1 WORD WORD …`). Anything typed
  before a prompt appears is dropped.
- A second signer-desktop on the same state directory is refused.
- After an erase over the protocol, it asks for a new device password and a new signer, with a new
  device id, takes over the same pseudo-terminal.

## Modules

| Module           | Purpose                                                                     |
| ---------------- | --------------------------------------------------------------------------- |
| `pty.rs`         | The pseudo-terminal, as a `Transport`                                       |
| `terminal_ui.rs` | `TerminalUi`, the `SignerUi` for a terminal, which prints app text inert    |
| `lines.rs`       | `Lines`, the typed input, which a new prompt empties, half a line included  |
| `args.rs`        | The command line                                                            |

## Limitation

The Frostsnap app can't use it yet: the app finds signers by USB product string, and the
`serialport` library can't open a pseudo-terminal on macOS. Hands-on testing waits for the Pi (2c).
The smoke test drives it with the app's `UsbSerialManager`, opening the pseudo-terminal as a file.
