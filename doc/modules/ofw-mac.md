# ofw-mac

This page covers the macOS platform layer in `wallet/crates/ofw-mac`. The crate hosts an `ofw-ui`
application inside a native AppKit window. It depends only on `ofw-ui` and links AppKit,
Foundation, CoreGraphics and Carbon through handwritten FFI. Along with `ofw-os` and `ofw-tls`, `ofw-mac` is one of the wallet crates that use `unsafe` code
for platform FFI.

Pure translation modules build on every target, so Linux builds pass and tests verify input, menus
and secure-input state without a window. AppKit, CoreGraphics and Carbon modules compile only on
macOS. Every Objective-C callback and the CoreGraphics release callback wrap their body in
`std::panic::catch_unwind` and return a fallback value on an unwinding panic. After catching a
panic in a callback that touches `App`, `catch_app_panic` republishes the snapshot through
`App::republish`, drops the composition in `ImeState`, reconciles Carbon secure input, discards the
native input context, and aborts the process if recovery itself panics. Recovery also drops the
stored cursor to the default, the cursor `App` takes as current after a panic. Aborting panics still
terminate the process, and Objective-C exceptions inside AppKit stay outside `catch_unwind`.

## Runtime

- `objc.rs` declares `objc_getClass`, `sel_registerName`, `objc_msgSend`, `objc_msgSendSuper`,
  `objc_allocateClassPair`, `class_addMethod`, `objc_getProtocol`, `class_addProtocol`,
  `objc_registerClassPair`, `objc_autoreleasePoolPush` and `objc_autoreleasePoolPop`.
- `objc_msg.rs` holds shared non-variadic `objc_msgSend` and `objc_msgSendSuper` wrappers, while
  `objc.rs`, `menu_mac.rs` and `clipboard.rs` cast `objc_msgSend` for local selectors.
- On `aarch64`, `objc_msgSend` returns `NSRect` in floating-point registers `d0` through `d3`,
  while `x86_64` calls `objc_msgSend_stret`.
- `objc_str.rs` holds `ns_string` and `from_ns_string`. `from_ns_string` copies UTF-8 bytes through
  `getBytes:maxLength:usedLength:encoding:options:range:remainingRange:` into a wipeable byte
  buffer. It keeps embedded NUL bytes and returns `None` on unpaired UTF-16 surrogates.
- `wipe.rs` holds wipe-on-drop guards that zero temporary keyboard, paste and IME text buffers.
- Every `unsafe` block carries a `// SAFETY:` comment. Cross-module FFI functions that dereference
  caller pointers are `unsafe fn` with `# Safety` contracts. Internal `a11y` runtime helpers verify
  object class and bridge membership on live main-thread proxies.
- `OwnedObj` pairs retained allocations with `release` on drop, and `AutoreleasePool` balances
  temporary Objective-C pools.

## Window

- `app.rs`, `app_state.rs`, `app_host.rs`, `app_effects.rs`, `app_delegate.rs` and `app_ime.rs`
  start `NSApplication` on the main thread with regular activation policy and run the event loop.
- Main-thread `AppState` lives in a `RefCell`. Callbacks drop every borrow before calling AppKit,
  and accessibility entry points use fallible borrows so re-entrant calls fail closed.
- `window.rs` builds a resizable `NSWindow` with `setContentMinSize:` sanitized through
  `sanitize_min_window_size` to match the initial frame rule, sets `OFWWindowDelegate`, and calls
  `makeFirstResponder:` through a `BOOL`-returning wrapper while discarding the returned `BOOL`.
- Window resize and `windowDidChangeBackingProperties:` calls update `App::resize` with the logical
  view size and active `backingScaleFactor`.
- `windowDidBecomeKey:` and `windowDidResignKey:` deliver `Event::FocusWindow` and update
  secure-input state. Losing key status or application activity aborts pending plain text, clears
  tracked secure keys and discards any active IME composition.
- `mark_window_closed` marks the window closed, advances the lifecycle generation, clears IME, menu
  and secure-key state, tears down accessibility elements and gates closed-window callbacks.

## Drawing

- `view.rs` registers `OFWView` as an `NSView` subclass whose `isFlipped` and
  `acceptsFirstResponder` methods return `YES`.
- `acceptsFirstMouse:` returns `NO`, so a click that activates an inactive window never presses a
  control during activation.
- `drawRect:` calls `App::render`, copies the frame into a detached `PixelFrame` and syncs the
  accessibility bridge after releasing the state borrow.
- `cg.rs` passes the frame to `CGDataProviderCreateWithData` with `int32_t` CoreGraphics rendering
  and interpolation enums, builds an sRGB `CGImage` and calls `CGContextDrawImage`.
- `Canvas` packs premultiplied `0xAARRGGBB` pixels, matching `kCGImageAlphaPremultipliedFirst`
  combined with host 32-bit byte order.
- A local vertical flip cancels `OFWView`'s flipped transform so canvas row zero draws at the top
  edge.

## Input

- `events.rs` and `keycodes.rs` hold pure functions for virtual key codes, modifier masks, mouse
  buttons, click counts, scroll deltas and coordinates.
- Special and function keys map by macOS virtual key code, so `kVK_Tab` (`48`) with Shift produces
  `Key::Tab` even when AppKit sends a backtab character.
- Character keys read `charactersIgnoringModifiers` first, and non-ASCII characters fall back to
  the key code's ASCII character when the ANSI table has a match.
- AppKit view points stay in logical points on Retina displays, so `OFWView` passes flipped logical
  coordinates to `ofw-ui`.
- Scroll deltas, backing scales and view points check finiteness after casting from `f64` to `f32`,
  and `sanitize_backing_scale` clamps positive finite scales to `[0.25, 8.0]` so extreme scales
  never trigger repeated relayouts.
- Notched mouse wheel ticks scale by 24 logical points per line, while precise trackpad deltas pass
  unscaled. `translate_scroll_deltas` negates AppKit vertical deltas so downward scrolling moves
  toolkit tables forward.
- `view_input.rs` wires pointer callbacks on `OFWView` through an `NSTrackingArea` and ignores
  mouse buttons above `2` on both presses and drags.

## Text

- `text_input.rs`, `text_input_batch.rs`, `text_input_sync.rs`, `text_input_drive.rs` and
  `text_input_pair.rs` hold the platform-free `ImeState` machine and batch delivery.
  `text_input_key_down.rs`, `text_input_query.rs`, `text_input_widths.rs` and `text_input_utf16.rs`
  hold the `keyDown:` bracket, UTF-16 offset tracking and snapshot queries.
- `text_input_mac.rs`, `text_input_mac_query.rs` and `text_input_ns.rs` attach the
  `NSTextInputClient` protocol to `OFWView` and gate callbacks on the live open view.
- `extract_text_arg` preserves failed UTF-8 conversion as `None` so invalid text never becomes a
  destructive empty edit. `PlainUtf16Widths` keeps plain UTF-16 replacement offsets aligned across
  display sanitization.
- `reconcile_post_preedit` and `sync_same_node_marked` align host marked text with widget
  materialization and `max_chars` truncation. Panic recovery cancels the owning widget preedit
  before clearing `ImeState`.
- `unmarkText` returns at once when no marked text is active without flushing buffered plain text.
- `keyDown:` routes `⌘X`, `⌘C`, `⌘V` and `⌘A` through the Edit menu path and calls
  `interpretKeyEvents:` without holding a state borrow. Only `begin_key_down` and the end of the
  outermost `keyDown:` reset key-down tracking.
- `drive_ime_key_down` brackets each `keyDown:`. A `keyDown:` that starts inside another one, such
  as from a nested run loop, pins its own focus. When it ends, the outer `keyDown:` keeps its origin
  and turns aborted, so its later callbacks, batches and finish deliver nothing. The bracket keeps
  the outer origin on the stack and restores it when the bracket drops, on return or on unwind. A
  panic caught outside the bracket therefore still restores that origin.
- A panic caught during a `keyDown:` aborts that key press and keeps its origin, so its later
  callbacks and its finish deliver nothing. A panic caught outside a key press resets key-down
  tracking. Either way, recovery advances the `ImeState` epoch, so the event batch in flight stops.
- `begin_key_down` records the focused node as the batch origin for every callback and
  `finish_key_down` in that key press. When focus leaves that node or its role turns
  `SecureTextField`, `ofw-mac` drops every later event of that `keyDown:`. `EventBatch` also skips
  `Event::Text` after a handled `Event::Key`. `ImeState::insert_text` emits nothing while focus
  rests on a `SecureTextField`.
- An `EventBatch` stops after any dispatch that changes `App::focus_changes`, aborts the key press,
  changes marked text or runs a nested `keyDown:`. Focus that leaves the origin and comes back
  within one dispatch therefore still ends the batch. IME batches and secure direct batches follow
  the same rule.
- The `ImeState` epoch advances each time `ImeState` commits, replaces, overwrites or clears marked
  text. A batch reads the epoch after its own `ImeState` step, so only a nested change stops it. A
  nested commit during an `ImeReplace` therefore drops the stale `ImePreedit` that followed.
- Before `begin_key_down` records the origin, `drive_ime_begin_key_down` syncs `ImeState` with the
  published snapshot. A composition that focus left behind ends first, and its owner gets an empty
  `Event::ImePreedit`. When the synced focus rests on a `SecureTextField`, the press it pins ends
  aborted at once. The press stays aborted if the field turns plain later.
- A composition belongs to the node that held focus when the composition started. When focus moves,
  the window resigns key status, focus rests on a secure field, or the focused node's role changes
  to `SecureTextField`, `ofw-mac` cancels the owner's preedit through `App::cancel_composition`.
  It then clears `ImeState`, calls `discardMarkedText` and emits nothing to any new focus. The
  cancel reaches the owner even behind a modal or while the window is locked.
  `TextInputHost::cancel_composition` carries it, and the AppKit host applies its effects.
- Active preedit updates emit `Event::ImePreedit` and suppress raw `Event::Key` events.
  `unmarkText` accepts the marked text as `Event::ImeCommit`.
- Callback order stays intact when one `keyDown:` starts and commits a composition, delivering
  `Event::ImePreedit` before `Event::ImeCommit`.
- When a callback flushes buffered plain text before a replacement or commit, `text_input_drive.rs`
  delivers that flushed `Event::Text` first and reads the fresh snapshot before converting the next
  UTF-16 range.
- Replacement ranges clamp to the focused field's published text and emit `Event::ImeReplace`, and
  `setMarkedText:` with a range sends an empty `ImeReplace` before `ImePreedit`.
- `utf16_range_to_scalars` converts ranges for replacements, `firstRectForCharacterRange:` and
  `attributedSubstringForProposedRange:`, expanding nonempty ranges outward to scalar boundaries
  while keeping empty ranges empty.
- Fields without published text receive no `ImeReplace` and report `{NSNotFound, 0}` from
  `selectedRange`. `markedRange` always agrees with `hasMarkedText`, falling back to the caret or
  `0` with the composition's UTF-16 length when the snapshot lacks a nonempty `marked_range`.
- With published text, `selectedRange` and `markedRange` return UTF-16 document offsets, and
  `attributedSubstringForProposedRange:actualRange:` slices UTF-16 character boundaries.
- `firstRectForCharacterRange:actualRange:` accepts a zero-width caret, writes the clamped
  `actualRange`, returns the first line's rectangle for multi-line ranges, and falls back when a
  cell or union rectangle overflows finite `f32` bounds.
- `characterIndexForPoint:` converts screen coordinates to the view and returns the UTF-16 offset
  of the hit character rectangle, or `NSNotFound`.
- Function-key scalars in `U+F700` through `U+F8FF` never produce `Event::Text`.
- `doCommandBySelector:` keeps key-based command routing, so custom macOS key bindings have no
  effect.

## Security

- While the focused node is a `SecureTextField`, `keyDown:` skips `interpretKeyEvents:`, discards
  any active composition, and delivers an `EventBatch` of `Event::Key` and printable `Event::Text`.
- `effects::is_secure_focus` calls `A11ySnapshot::is_secure_focus`, so the host and `ofw-ui` agree.
  It also holds while the snapshot is locked. `ofw-ui` locks the window after an ambiguous build:
  one that gives one id to two nodes, one whose seal would remove the root or a modal node, or one
  after which two widgets' ids resolve to one live id. The lock clears focus, but keys in a locked
  window still skip the input method, and secure event input stays on until the lock ends. `App`
  drops those keys. The host reads `A11ySnapshot::locked`, because every secure check reads a
  snapshot, often one saved before an event. One flag on the snapshot covers each of them. `ofw-ui`
  counts a lock and an unlock as focus changes, so a key press stops at either. Its later
  `Event::Text` never reaches a widget on the other side.
- The space bar sends `Key::Space` and `Event::Text`. `ofw-ui` stops `Key::Space` at the secure
  field like a character key, so no ancestor sees the press or drops the typed space. Every other
  named key reports a control or function-key character and sends no `Event::Text`.
- `secure_keys.rs` holds `SecureKeyTracker`, which tracks physical `keyCode` values for secure
  typing presses so `keyUp:` never leaks after focus, role or modifier changes.
- `secure.rs` holds `SecureInputState`, initialized from `NSApplication.isActive`. It reconciles
  desired secure-input state from focus, key-window, app-active and open flags against confirmed
  Carbon state in `secure_mac.rs`.
- Direct secure typing stops while `EnableSecureEventInput` is unconfirmed. Failed
  `DisableSecureEventInput` calls schedule bounded main-thread retries through `OFWAppDelegate`.
- `app_effects.rs` validates window, lock, key-window, app-active and paste-target eligibility
  before reading `NSPasteboard`. It revalidates after the read and wipes the string on any change.
- `EffectBatch::from_step` captures transient mid-step locks across `sync_focus_state`, and
  `run_effect_batch` stops trailing effects and clears the menu opener when a popup locks or closes
  the window.
- `effects.rs` records whether a `SecureTextField` held focus before or after `App` produced an
  `EffectBatch` and drops `AppEffect::Clipboard` as a second guard behind `ofw-ui`, keeping that
  event-time check across nested context-menu run loops.
- `ImeState` implements `Debug` by hand and prints `..` for marked and pending text, and `ofw-ui`
  omits `text` from secure snapshots.

## Menus

- `menu_bar.rs` builds the default macOS menu bar with App, File, Edit, View, Window and Help
  menus.
- Only the built-in menu bar carries `MenuAction::Standard` and `MenuAction::MenuBar` actions.
- Standard macOS actions target `NSApp` or the responder chain, while `MenuBar` items invoke
  `menuBarItemChosen:` on `OFWMenuTarget`.
- Cut, Copy, Select All and Settings send `⌘X`, `⌘C`, `⌘A` and `⌘,` as `Event::Key`, while Edit
  Paste sends `Event::Paste` when the pasteboard holds text. Every Edit menu command commits active
  marked text first, matching `unmarkText`. A press can refuse that commit, as during an aborted
  outer `keyDown:`. Marked text then stays, and the command delivers nothing.
- The commit and the Edit command go out as one `EventBatch` from the focused node. A commit that
  moves focus, turns the field secure, changes marked text or runs a nested `keyDown:` stops the
  command, even when focus comes back. A composition that focus left behind ends the press, and
  its owner gets an empty `Event::ImePreedit`. `discardMarkedText` runs for the composition the
  press committed, but never while a newer composition is active.
- `translate_menu_spec` maps every caller `MenuSpec` entry in `AppEffect::ShowMenu` to
  `MenuAction::Context(id)`, never to Quit, Hide or any other `StandardAction`.
- Choosing a context menu item invokes `contextMenuItemChosen:` on `OFWMenuTarget`, delivers
  `Event::MenuCommand(id)` through `App::deliver_to_opener` to the widget recorded as the opener in
  `AppEffect::ShowMenu`, and drops the command when that widget is missing or ineligible.
- `menu_mac.rs` disables `autoenablesItems` so `MenuSpec` enabled flags apply, checks context menu
  points for finiteness, and opens menus through `popUpMenuPositioningItem:atLocation:inView:`.
  Menus with only separators or no items skip the popup and leave any stored right press untouched.
  `popup_context_menu` ignores AppKit's `BOOL` result because `NO` means cancelled tracking rather
  than a skipped loop.
- `ofw-mac` stores the click point on `rightMouseDown:` and clears that point on `rightMouseUp:`,
  window resign-key, window close, and after a popup's synthetic release.
- `show_context_menu` reads the stored press after the popup returns, so a deferred drag menu gets
  its release while a window blur sends no release.

## Clipboard

- `clipboard.rs` reads and writes plain UTF-8 strings through `NSPasteboard.generalPasteboard` with
  `NSPasteboardTypeString`.
- `AppEffect::Clipboard` writes the string to the pasteboard unless `ofw-ui` or `EffectBatch`
  recorded secure focus for the event that produced the batch.
- Edit Paste and `⌘V` send `Event::Paste` with the pasteboard string, send nothing when the
  pasteboard is empty, and never send `Event::Text`.

## Accessibility

- `a11y/map.rs` and `a11y/tree.rs` map all 34 toolkit roles, screen frames, announcement priorities
  and one reciprocal effective hierarchy without `unsafe` code. In-canvas `Role::Dialog` and
  `Role::AlertDialog` map to `AXGroup` with `AXDialog` and `AXSystemDialog` subroles. The effective
  hierarchy applies root clipping, prunes `INACCESSIBLE` containers, reparents `relations.owns`
  targets and defines modal scope.
- `a11y/runtime.rs` registers `OFAccessibilityElement` on `NSAccessibilityElement`, adds the
  `_ofw_node_id` ivar and attaches the `NSAccessibility` protocol. `enable_protected_content` caches
  only a successful `YES` from `NSAccessibilitySetMayContainProtectedContent` so earlier failures
  retry.
- `with_live_node` checks object class, open unlocked state and `state.a11y.element(id) == this`.
  Retired proxies zero `_ofw_node_id` so reused node ids never revive stale proxies.
- `a11y/bridge.rs`, `a11y/bridge_alloc.rs` and `a11y/bridge_sync.rs` allocate, retain, release and
  post strictly outside `STATE` borrows and serialize sync plans so re-entrant syncs never overlap.
- `a11y/canvas.rs` verifies `state.view == this` on every view callback. `HeadlessA11y` requires
  the main thread, refuses replacing live `AppState`, suppresses live side effects and marks closed
  on drop.
- `a11y/allowed.rs` uses an explicit selector allowlist that denies unrecognized inherited text and
  action selectors, modal-ancestor mutations and unsupported `AXColumns` aliases.
- `a11y/custom_action.rs` registers `OFWCustomAction` to dispatch custom actions by stable token
  and `item.id` instead of localized name, and adds a toggle-selection action on press-and-toggle
  rows.
- `a11y/element.rs`, `a11y/element_state.rs` and `a11y/value.rs` expose plain `TextInfo` values,
  writable `setAccessibilityValue:`, normalized radio selection and `accessibilitySelectedChildren`.
- `Role::SecureTextField` reports `AXSecureTextField` and `isAccessibilityProtectedContent` as
  `YES`, returns `nil` for value and text getters and blocks every text selector and selection or
  value notification.
- `a11y/table.rs` and `a11y/table_item.rs` retain `this` across `ScrollToRow`, exclude empty status
  rows from data rows and check nonempty bounds for `AXVisibleRows`.
- `a11y/text.rs` and `a11y/text_geom.rs` support CRLF, CR and LF lines, composed grapheme clusters,
  clip intersection and bounded range frames without whole-node fallback on empty geometry.
- `a11y/notify.rs` and `a11y/notify_state.rs` diff effective focus (targeting `NSApplication` when
  cleared), exposed values, logical row counts, container selections and layout geometry with
  `AXUIElementsKey`.

## Example

- `examples/window.rs` shows a `Row` of coloured palette boxes and one focusable input box through
  `ofw_mac::run`.
- The ignored `opens_a_window` test in `tests/translate.rs` builds the `window` example first,
  spawns the built binary and checks its two-second run.

## Tests

- `tests/translate.rs` and `tests/hygiene.rs` verify key codes, modifiers, coordinates, `f32`
  finiteness and overflow checks across window sizes, backing scales, IME bounds and menu points,
  mouse drag button filtering, cursors and `MenuSpec` translation.
- `tests/context_menu.rs`, `tests/menu_opener.rs`, `tests/right_press.rs` and
  `tests/clipboard_guard.rs` verify menu opener gating, right-press lifetimes, paste commands and
  event-time clipboard blocking.
- `tests/secure_input.rs`, `tests/secure_recovery.rs`, `tests/secure_space.rs`,
  `tests/secure_lock.rs` and `tests/lock_batch.rs` verify level-triggered `SecureInputState`
  reconciliation, Carbon `OSStatus` retries, nested reconciles, panic recovery, direct key routing
  on secure fields, the space bar under an ancestor that handles `Key::Space`, `ImeState` debug
  redaction and frame event draining. They also check that a locked window keeps secure input on and
  keys off the input method, and that plain focus after the lock turns secure input off. A key press
  stops at the lock or the unlock it causes.
- The key press tests live in `tests/event_batch.rs`, `tests/key_down_batch.rs`,
  `tests/key_down_sync.rs`, `tests/batch_focus_return.rs`, `tests/key_down_recovery.rs`,
  `tests/key_down_nesting.rs` and `tests/marked_text_epoch.rs`. They pin `keyDown:` batches to
  their focus across callbacks and `sync_focus_state`. They cover role transitions to
  `SecureTextField`, stale compositions at the start of a key press and presses pinned on a secure
  field. They also cover batches that stop when focus leaves and returns or when marked text
  changes. Further cases cover panic recovery inside a key press, nested key presses and `Key`
  suppression of trailing `Text`. `tests/common` holds the shared `Probe` widget and `ProbeHost`.
- `tests/ime_cancel_blocked.rs` verifies that a composition discarded behind a modal or by a lock
  still cancels its owner.
- `tests/ime.rs`, `tests/ime_client.rs`, `tests/ime_ownership.rs` and `tests/ime_ranges.rs` verify
  composition ownership, preedit cancellation, Edit-menu commits, UTF-16 scalar expansion, range
  queries, hit-testing, NUL preservation and `U+F700` filtering.
- `tests/edit_command_batch.rs` verifies that a commit which turns the field secure, moves focus
  away and back or starts a nested composition stops the Edit command. It also covers the input
  context discard and a stale composition at the press. A commit that an aborted outer press
  refuses delivers no command.
- `tests/a11y_map.rs` verifies all 34 role mappings, coordinate flips, priority levels, event
  notifications and hit-test subtree pruning on every target.
- `tests/a11y_elements.rs`, `tests/a11y_isolation.rs`, `tests/a11y_table_text.rs`,
  `tests/a11y_hardening.rs` and `tests/a11y_semantics.rs` run on the macOS main thread with
  `harness = false` and query live `OFAccessibilityElement` proxies without opening a window. They
  cover table UAF retention, retired proxy non-revival, canvas isolation, selector allowlists,
  stable custom action ids, modal-owned hierarchy, status rows, capabilities and text geometry.
- `tests/mac_hardening.rs` verifies keystroke wiping, secure `keyUp:` tracking, pasteboard checks
  and Carbon failure gating. `tests/mac_hardening_ime.rs` and `tests/mac_hardening_lock.rs` verify
  IME re-entrancy, blur abort, `max_chars` reconciliation, UTF-16 display mapping, transient locks
  and scroll direction.
- The ignored `voiceover_sees_the_demo` test in `tests/a11y_voiceover.rs` launches the `window`
  example and queries `AXWindows` through `ApplicationServices`.
- Unit tests in `objc.rs`, `cg.rs`, `view.rs`, `a11y/runtime.rs` and `a11y/notify_tests.rs` verify
  `NSString` NUL round-trips, panic catching, sRGB blitting and `acceptsFirstMouse:`. They also
  verify foreign-object rejection and secure notification scrubbing.
