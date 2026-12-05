# signer-laptop

## Parked

The laptop signer is parked. Its code stays in the repository and still builds and tests, but
no more work is planned and it is not recommended for real funds. Its GUI library copies secrets
it can't wipe. [Phone signers](../design/phone-signer.md) replace the laptop as reference signers.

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

- The session runs on its own thread, stepped in a loop. The window never waits on the cable or
  the disk, and the session keeps answering the app while the window is hidden.
- Unlocking and creating run as a `Job`, so the window shows a spinner while Argon2id works.
- `Engine` stops its thread when dropped, so locking drops the running signer.

## Prompts (`prompts.rs`)

- `LaptopUi` is the `SignerUi`. Each prompt puts a `Screen` up in `Prompts` with a new number.
- The window answers with `Prompts::answer(number, answer)`. The answer counts only while screen
  `number` is up and unanswered, and only if the screen takes that kind of answer. Word entry
  takes words or a cancel, and a question takes a yes or a no. A new screen drops an answer the
  session hasn't taken yet.
- `close(number)` takes down a screen that only informs the user. These are backup
  checked, backup saved, name preview and app too old.

## Screens (`screens/`)

- `PromptView` arms a prompt `ARM_DELAY` (0.6 s, window time) after it first shows, and its buttons
  stay disabled until the prompt arms. Its widgets live under an id made from the screen's number.
  Focus is dropped when a new screen comes up, and egui's copies of typed words (text-edit undo
  history) are removed when the screen goes.
- No button is a default, so Enter presses nothing on a prompt until the user moves to a button with
  Tab. Keyboard users rely on Tab and Enter. Focus never carries to the next prompt. In the word
  picker, Enter takes the only completion and moves to the next word. The picker consumes the key,
  so the key never reaches the next word.
- `boxed` shows every string a prompt got from the app. It makes the string inert and shows it in
  monospace, in a separate frame. Inert text keeps one combining mark per character, because
  egui draws a pile of them far above and below its line. Backup words are labels that can't be
  selected.
- Locking, or a session that ends, drops egui's state for every text field. `PromptView` wipes
  its typed words when dropped.
- `home` is drawn from `HomeView` and the engine's status, and returns an action for `Running` to
  perform.

## Cable (`cable.rs`)

- `Cable<P>` is the session's `Transport`. With no port, reads wait out their timeout. A write
  with no port, or to a port that fails, returns `TimedOut`, so the session starts over and waits
  for the app's magic bytes (decision 16). The cable drops a port that fails and reports the
  failure through the `Socket`. A timed-out write doesn't unplug the port.
- The window plugs a port in through the `Socket`. The cable takes it up before its next read or
  write, and clears any failure the old port reported meanwhile. A failure, and the clearing of
  one, wakes the window.
- The cable writes the reset signal (`0x03`) to each port it takes up and each port it lets go of,
  including when it is dropped. Unlike a USB signer, a serial adapter never leaves the bus. Without
  the signal, the app would keep waiting on a session that ended at a lock or a crash.

## Ports (`ports.rs`)

- `SerialPorts` lists USB serial ports only, sorted by path. On macOS it leaves out the dial-in
  twin of each call-out port. The product string comes from the system unchanged.
- `SerialLink` opens a port exclusively at 19200 8N1, with no flow control. A read that times out
  returns zero bytes. A read that returns zero bytes without a timeout means the port is gone.
- The last port is remembered in `<state dir>.port`, beside the state directory and not in it,
  because everything in a state directory is sealed. `main` makes the state path absolute first and
  refuses one that ends in `..`, so the file always lands beside the state directory. An erase
  leaves the file, so the signer that takes the erased one's place opens the same port.

## State (`state.rs`)

- `create` makes the parent folders, then calls `StateDir::create`. `unlock` turns each
  `OpenError` into a sentence for the user.
- On macOS, both mark the state directory excluded from Time Machine. They write the extended
  attribute that `tmutil addexclusion` writes, because `tmutil` itself can take 10 s waiting on
  the backup daemon. A failure shows as a warning on the home screen.

## Edge cases

- When the app erases the signer, the session confirms, sends `EraseConfirmed` and the reset
  signal, and ends. The window asks for a device password for the new signer, which opens the
  remembered port again, with a new device id.
- When the session fails (in storage), the window goes back to the unlock screen and says why.
- The idle lock counts only input in the window. Prompts from the app don't count, or an app
  sending them could keep an unattended signer unlocked.
- egui's default fonts have no glyph for some characters, and those show as tofu boxes. The
  replacement mark `◊` has a glyph in every family.
