# Wallet accessibility

This note will define the schema of OpenFROST Wallet's accessibility tree. The schema is due before
the wallet's phase 1 starts, so the toolkit builds against the schema from its first widget. Until
then, the note sets out the requirements. [The wallet's design](wallet.md#accessibility) has the
rest of the plan.

## Requirements

- **Release.** Accessibility is required, and it lands before 1.0.
- **Platform.** The wallet reaches screen readers through the OS's own accessibility APIs, with
  NSAccessibility on macOS and AT-SPI on Linux, through handwritten FFI and no crates
  ([decision 26](../decisions.md#26-the-wallet-draws-its-own-interface-on-the-oss-window-apis)).
- **Tree.** The toolkit exposes an accessibility tree. Each element has a role, a name, a value,
  states, actions and its frame on the screen. Text fields also expose text ranges and the
  selection. Live announcements report changes away from the focus, such as a signer that
  connects.
- **Keyboard.** Every task works from the keyboard, with a visible focus.
- **Scaling.** The toolkit follows the OS's text scaling.
- **Bridges.** The macOS bridge lands with phase 2, and the Linux bridge lands with phase 6. Phase
  7 signs off with manual VoiceOver and Orca passes.

## Schema

The schema isn't written yet. It will name each widget's role, name, value, states and actions,
and the announcements each screen makes.
