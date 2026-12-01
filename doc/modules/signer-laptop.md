# signer-laptop

The laptop signer. How to build, run and wire it is in
[the crate's README](../../crates/signer-laptop/README.md). This page covers internals.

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
- `Engine` stops its thread when dropped: locking drops the running signer.

## Prompts (`prompts.rs`)

- `LaptopUi` is the `SignerUi`. Each prompt puts a `Screen` up in `Prompts` with a new number.
- The window answers with `Prompts::answer(number, answer)`. It counts only while screen
  `number` is up, unanswered, and takes that kind of answer: words only for word entry, a yes
  only for a question. A new screen drops an answer the session hasn't taken yet.
- `close(number)` takes down a screen that only tells something (backup checked or saved, name
  preview, app too old).

## Screens (`screens/`)

- `PromptView` arms a prompt `ARM_DELAY` (0.6 s, window time) after it first shows. Until then its
  buttons are disabled. Its widgets live under an id made from the screen's number, focus is
  dropped when a new screen comes up, and egui's copies of typed words (text-edit undo history)
  are removed when it goes.
- No button is a default, so Enter does nothing on a prompt until the user moves to a button
  with Tab; keyboard users need that. Focus never carries to the next prompt. In the word picker,
  Enter takes the only completion and moves to the next word, and is used up there.
- `boxed` shows every string a prompt got from the app: made inert, in a frame of its own, in
  monospace. Inert keeps one combining mark per character: a pile of them draws far above and
  below its line. Backup words are labels that can't be selected.
- Locking, or a session that ends, drops egui's state for every text field, and `PromptView`
  wipes its typed words when dropped.
- `home` is drawn from `HomeView` and the engine's status, and returns an action; `Running` acts
  on it.

## The cable (`cable.rs`)

- `Cable<P>` is the session's `Transport`. With no port, reads wait out their timeout and writes
  go nowhere. A port that fails is dropped and the failure is reported through the `Socket`; the
  session carries on.
- The window plugs a port in through the `Socket`; the cable takes it up before its next read or
  write, and clears any failure the old port reported meanwhile. A failure wakes the window.
- It writes the reset signal (`0x03`) to each port it takes up and each it lets go of, including
  when it is dropped. A serial adapter never goes away the way a USB signer does, so without it
  the app would keep waiting on a session that ended at a lock or a crash.

## Ports (`ports.rs`)

- `SerialPorts` lists USB serial ports only, sorted by path, with macOS's dial-in twin of each
  call-out port left out. The product string is shown as the system reports it.
- `SerialLink` opens a port exclusively at 19200 8N1, no flow control. A read that times out is
  zero bytes; a read that returns zero bytes is a port that's gone.
- The last port is remembered in `<state dir>.port`, beside the state directory, not in it:
  everything in a state directory is sealed. `main` makes the state path absolute first, and
  refuses one ending in `..`, so the file always lands beside it. An erase leaves it, so the signer that takes the
  erased one's place opens the same port.

## State (`state.rs`)

- `create` makes the parent folders, then `StateDir::create`. `unlock` turns each `OpenError`
  into a sentence for the user.
- On macOS both mark the state directory excluded from Time Machine: the extended attribute
  `tmutil addexclusion` writes. `tmutil` itself can take 10 s, waiting on the backup daemon. A
  failure shows as a warning on the home screen.

## Edge cases

- The app erases the signer: the session confirms, sends `EraseConfirmed` and the reset signal,
  and ends. The window asks for a device password for the new signer, which opens the remembered
  port again, with a new device id.
- The session fails (storage): the window goes back to the unlock screen and says why.
- The idle lock counts only input in the window. Prompts from the app don't count, or an app
  sending them could keep an unattended signer unlocked.
- Characters egui's default fonts can't draw show as tofu boxes; the replacement mark `◊` is
  drawn by them in every family.
