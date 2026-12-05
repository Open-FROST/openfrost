# signer-laptop

## Parked

The project parked the laptop signer. Its code stays in the repository and still builds and
tests. The project plans no more work on the laptop signer and doesn't recommend it for real
funds. Its GUI library copies secrets that the signer can't wipe.
[Phone signers](../design/phone-signer.md) replace the laptop as reference signers.

This page covers the laptop signer's internals. The
[crate's README](../../crates/signer-laptop/README.md) says how to build, run and wire the signer.

## Threads

```text
window thread (egui)                       session thread (Engine)
  App ── Gate: password forms ── Job ──▶ StateDir::create / open (Argon2id, ~1 s)
   │
   └─ Running ── PromptView ◀── Prompts ◀── LaptopUi (SignerUi) ◀── Flows ◀── Session
        │            │  answer(number) ──▶ Prompts ──▶ poll() ─────────────────┘   │
        ├─ home ── Socket ──── plug(port) ──▶ Cable ◀──── read / write ───────────┘
        └─ Engine::status (name, connected) ◀── published after each step
```

- `Engine` steps the session in a loop on the session's own thread. The window never waits on the
  cable or the disk, and the session keeps answering the app while the window is hidden.
- An unlock or a create runs as a `Job`, so the window shows a spinner while Argon2id works.
- `Engine` stops its thread on drop, so a lock drops the running signer.

## Prompts (`prompts.rs`)

- `LaptopUi` is the `SignerUi`. Each prompt places a `Screen` in `Prompts` under a new number.
- The window answers with `Prompts::answer(number, answer)`. The answer counts only while screen
  `number` is up and unanswered, and only when the screen takes that kind of answer. Word entry
  takes words or a cancel, and a question takes a yes or a no. A new screen drops an answer that
  the session hasn't taken yet.
- `close(number)` removes a screen that only informs the user. Four screens only inform the user.
  - Backup checked
  - Backup saved
  - Name preview
  - App too old

## Screens (`screens/`)

- `PromptView` arms a prompt `ARM_DELAY` (0.6 s, window time) after the prompt first shows. Its
  buttons stay disabled until the prompt arms. Its widgets live under an id made from the
  screen's number. It drops focus when a new screen appears, and it removes egui's copies of typed
  words (text-edit undo history) when the screen goes.
- No button is a default, so Enter presses nothing on a prompt until the user moves to a button
  with Tab. Keyboard users rely on Tab and Enter. Focus never carries to the next prompt. In the
  word picker, Enter takes the only completion and moves to the next word. The picker consumes
  the key, so the key never reaches the next word.
- `boxed` shows every string that a prompt got from the app. It makes the string inert and shows
  it in monospace, in a separate frame. Inert text keeps one combining mark per character,
  because egui draws a pile of them far above and below its line. Backup words are labels that
  the user can't select.
- A lock, or a session that ends, drops egui's state for every text field. `PromptView` wipes its
  typed words on drop.
- `home` draws the home screen from `HomeView` and the engine's status, and returns an action for
  `Running` to perform.

## Cable (`cable.rs`)

- `Cable<P>` is the session's `Transport`. With no port, a read waits for its full timeout. A
  write with no port, or to a port that fails, returns `TimedOut`. The session then starts over
  and waits for the app's magic bytes (decision 16). The cable drops a port that fails and
  reports the failure through the `Socket`. A timed-out write doesn't unplug the port.
- The window plugs a port into the cable through the `Socket`. The cable switches to the new port
  before its next read or write. It clears any failure that the old port reported in the
  meantime. Both a new failure and the clearance of a failure wake the window.
- The cable writes the reset signal (`0x03`) to each port that it takes or releases, including on
  its own drop. Unlike a USB signer, a serial adapter never leaves the bus. Without the signal,
  the app would keep waiting on a session that ended at a lock or a crash.

## Ports (`ports.rs`)

- `SerialPorts` lists only USB serial ports, sorted by path. On macOS it omits the dial-in twin of
  each call-out port. The product string comes from the system unchanged.
- `SerialLink` opens a port exclusively at 19200 8N1, with no flow control. A read that times out
  returns zero bytes. A read that returns zero bytes without a timeout means the port is gone.
- The signer remembers the last port in `<state dir>.port`, beside the state directory. The
  storage seals everything inside a state directory, so the port file stays outside the
  directory. `main` first makes the state path absolute and refuses a path that ends in `..`.
  The file therefore always lands beside the state directory. An erase keeps the file, so the
  signer that replaces the erased signer opens the same port.

## State (`state.rs`)

- `create` makes the parent folders, then calls `StateDir::create`. `unlock` turns each
  `OpenError` into a sentence for the user.
- On macOS, both functions exclude the state directory from Time Machine. They write the
  extended attribute that `tmutil addexclusion` writes, because `tmutil` itself can wait 10 s for
  the backup daemon. A failure shows as a warning on the home screen.

## Edge cases

- After the app erases the signer, the session confirms, sends `EraseConfirmed` and the reset
  signal, and ends. The window then asks for a device password for the new signer. The new
  signer gets a new device id and opens the remembered port again.
- The window goes back to the unlock screen when the session fails (in storage), and the window
  says why.
- The idle lock counts only input in the window. Prompts from the app don't count, because an
  app could otherwise send prompts to keep an unattended signer unlocked.
- egui's default fonts have no glyph for some characters, and those characters show as tofu
  boxes. The replacement mark `◊` has a glyph in every family.
