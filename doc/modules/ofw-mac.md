# ofw-mac

This page covers the macOS platform layer in `wallet/crates/ofw-mac`. The crate hosts an `ofw-ui`
application inside a native AppKit window. It depends only on `ofw-ui` and links AppKit,
Foundation, CoreGraphics and Carbon through handwritten FFI. Along with `ofw-os` and `ofw-tls`,
`ofw-mac` is one of the wallet crates that use `unsafe` code for platform FFI.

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
  `objc.rs`, `workspace.rs`, `menu_mac.rs`, `menu_target.rs` and `clipboard.rs` cast `objc_msgSend`
  for local selectors.
- On `aarch64`, `objc_msgSend` returns `NSRect` in floating-point registers `d0` through `d3`,
  while `x86_64` calls `objc_msgSend_stret`.
- `objc_str.rs` holds `ns_string` and `from_ns_string`. `from_ns_string` copies UTF-8 bytes through
  `getBytes:maxLength:usedLength:encoding:options:range:remainingRange:` into a wipeable byte
  buffer. It keeps embedded NUL bytes and returns `None` on unpaired UTF-16 surrogates or on
  strings whose UTF-8 copy could pass 16 MiB.
- `wipe.rs` holds wipe-on-drop guards that zero temporary keyboard, paste and IME text buffers.
  `EventBatch` wipes its undelivered events on drop, so a rejected, aborted or unwound batch never
  frees typed text unwiped. Every event guard calls `key_wipe::wipe_event`, which overwrites the
  character of a character or space key and its modifiers with volatile stores, then runs
  `Event::wipe_text`, so the batch, delivery and unwind guards free no typed keystroke either.
  `ofw-ui` forbids `unsafe`, so its own clearing of those fields is a best effort. `WipeOptEvent`
  owns the translated key in `keyDown:`, `keyUp:`, `plan_key_down` and `finish_key_down`, so the
  original keystroke is wiped too when a press is refused, a release drops, a key is suppressed,
  or a step unwinds.
- A host routes an event in place. `TextInputHost::dispatch_mut` and `deliver_to_mut`, and
  `EffectHost::deliver_to_opener_mut`, are the methods a host must implement, and the caller owns
  and wipes the event. The by-value `dispatch`, `deliver_to` and `deliver_to_opener` hold the event
  in a `WipeEventGuard` and call them, so no host moves text out of a caller's guard, and a host
  that drops an event still leaves it wiped. `app::dispatch_event_mut` wipes on every path, also
  with no `AppState`.
- Every `unsafe` block carries a `// SAFETY:` comment. Cross-module FFI functions that dereference
  caller pointers are `unsafe fn` with `# Safety` contracts. Internal `a11y` runtime helpers verify
  object class and bridge membership on live main-thread proxies.
- `OwnedObj` pairs retained allocations with `release` on drop, and `AutoreleasePool` balances
  temporary Objective-C pools.

## Window

- `app.rs`, `app_state.rs`, `app_host.rs`, `app_effects.rs`, `app_delegate.rs`, `app_ime.rs` and
  `app_keys.rs` start `NSApplication` on the main thread with regular activation policy and run
  the event loop.
- Main-thread `AppState` lives in a `RefCell`. Callbacks drop every borrow before calling AppKit,
  and accessibility entry points use fallible borrows so re-entrant calls fail closed.
- `window.rs` builds a resizable `NSWindow` with `setContentMinSize:` sanitized through
  `sanitize_min_window_size` to match the initial frame rule, sets `OFWWindowDelegate`, and calls
  `makeFirstResponder:` through a `BOOL`-returning wrapper while discarding the returned `BOOL`.
- Window resize and `windowDidChangeBackingProperties:` calls update `App::resize` with the logical
  view size and active `backingScaleFactor`.
- `windowDidBecomeKey:` and `windowDidResignKey:` deliver `Event::FocusWindow` and update
  secure-input state. Losing key status or application activity aborts pending plain text,
  advances the secure-key focus generation and discards any active IME composition. Held secure
  keys stay tracked until `keyUp:`, so none repeats or releases after the switch.
- `mark_window_closed` marks the window closed, advances the lifecycle generation, clears IME, menu
  and secure-key state, tears down accessibility elements and gates closed-window callbacks. It
  runs on `windowWillClose:` and `applicationWillTerminate:`.

## Motion and text size

`workspace.rs` reads [Reduce Motion](https://developer.apple.com/documentation/appkit/nsworkspace/accessibilitydisplayshouldreducemotion?language=objc)
before showing the window. It registers the delegate on the shared workspace's notification center
and reads the preference again on each
[display change](https://developer.apple.com/documentation/appkit/nsworkspace/accessibilitydisplayoptionsdidchangenotification).
The delegate sends updates to the main thread. Closing the window removes the observer.
If the first refresh unwinds, the installation guard removes it before dropping the host.

Apple's [Text Size slider](https://support.apple.com/en-lk/guide/mac-help/mchld786f2cd/mac)
targets the desktop, sidebars and listed apps. AppKit has no documented reading scale for this
custom canvas. View offers Bigger (⌘+ or ⌘=), Smaller (⌘−) and Actual Size (⌘0). A hidden
equivalent lets the unshifted key invoke the same Bigger command. The host rounds the initial
size to a ten percentage point step between 100% and 200%. Actual Size returns to 100%.
`preferences.rs` applies both preferences through `App::set_theme`, preserving focus, selection
and the window's backing scale. It requests a new frame, and the bridge synchronizes accessibility and posts the resulting
changes right away, without waiting for that frame. A locked window still clears access
immediately.

`run` keeps changes for the session. For persistence, load the saved factor into the initial theme
with `Theme::with_text_size_action(TextSizeAction::Restore(factor))`. Call
`run_with_text_scale(app, title, min_size, save)`. The host calls `save(factor)` on the main thread
after a View command changes the size. The caller owns storage. A command at a limit and a change
to Reduce Motion leave the saved factor alone.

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
  The driver asks `TextInputHost::refuse_ime_edit` before storing marked text or
  buffering an insertion. The native host and the paired `App` host ask the focused
  field to check the proposed value. Plain insertions include pending text from the
  same press after function-key filtering. A replacement uses the field's composed
  text and the converted scalar range. An explicit mark replaces its range in
  one provisional edit. No intermediate deletion reaches the form.

  A refusal ends the composition and aborts the press. The driver wipes marked
  and pending input and discards the native input context. A later `unmarkText`
  has nothing to commit. The native host clears its copies before announcing the
  error because AppKit can call back during delivery.

- `App::ime_text` reads the focused ordinary field's real text with its current
  mark in place. The input method can read characters that appear as lozenges
  on screen and in the accessibility tree. Secure fields and locked windows
  provide no input document.
  Hosts that wrap an `App` should forward `TextInputHost::ime_text` to it.
  Use `drive_insert_text` and `drive_set_marked_text` for ordinary fields.
  The lower-level `ImeState` methods take a snapshot and expect custom
  widgets to publish unfiltered text in `TextInfo`. A low-level callback can
  detect that focus moved. Call `sync_snapshot` after the callback and cancel
  the returned owner's preedit before sending more input. The drivers do this
  for their hosts. `sync_focus` can collect a pending cancellation when the
  caller already knows the owner. If a field materializes its mark during a
  press, a command for that field can still run after cancellation while
  the press and focus remain unchanged.
  `text_input_key_down.rs` brackets each key press. `text_input_query.rs` and
  `text_input_utf16.rs` convert ranges against the current document.
- `text_input_mac.rs`, `text_input_mac_query.rs` and `text_input_ns.rs` attach the
  `NSTextInputClient` protocol to `OFWView` and gate callbacks on the live open view.
- `extract_text_arg` preserves failed UTF-8 conversion as `None` so invalid text never becomes a
  destructive empty edit.
- A commit keeps the owner of its composition until the driver has dispatched the commit's
  events, and then forgets it. A panic in the widget's commit handler therefore still cancels that
  owner's preedit, while a later panic cancels nothing. An Edit command goes out in one batch with
  the commit before it, so a panic in the command's handler cancels the owner's preedit too. The
  commit already ended that preedit, so the empty `Event::ImePreedit` changes nothing.
- `reconcile_post_preedit` and `sync_same_node_marked` align host marked text with widget
  materialization and `max_chars` truncation. A node that publishes no marked range and cannot take
  a preedit ends the composition and discards the native marked text: a node that is not editable, a
  read-only or disabled field, and a field that publishes `TextInfo` and sets its text through an
  action. An editable field without `TextInfo` keeps its composition, and there a replacement of
  exactly the marked range commits it, since the marked range is the only range such a field
  reports. Any other replacement range there names no text: it inserts and commits nothing, wipes
  the marked text and leaves no composition, as `insert_replacement` does for a range it cannot
  resolve. Marked text stored while no widget had focus is discarded the same way. A field that
  turns read-only, disabled or not editable while it composes ends the composition at the next sync:
  the driver wipes the marked text, cancels the field's preedit with an empty `Event::ImePreedit`
  and discards the native marked text. It never commits, since the field could not take the text.
  Panic recovery first clears `ImeState`, keeps the owner of the composition it held, and then
  cancels that owner's widget preedit.
- After the batch of a `setMarkedText:`, the driver syncs `ImeState` with the snapshot, as the
  native host does after every event. A replacement that moves focus therefore ends the
  composition it left behind, and its owner gets an empty `Event::ImePreedit`. A newer composition
  on the new focus stays.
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
  text. A batch reads the epoch after its own `ImeState` step, so only a nested change stops it.
  A nested commit during a marked replacement leaves no pending preedit.
- Before `begin_key_down` records the origin, `drive_ime_begin_key_down` syncs `ImeState` with the
  published snapshot. A composition that focus left behind ends first, and its owner gets an empty
  `Event::ImePreedit`. When the synced focus rests on a `SecureTextField`, the press it pins ends
  aborted at once. The press stays aborted if the field turns plain later.
- A composition belongs to the node that held focus when the composition started. When focus moves,
  the window resigns key status, focus rests on a secure field, or the focused node's role changes
  to `SecureTextField`, `ofw-mac` first clears `ImeState` and keeps the owner of the composition
  it held. It then cancels that owner's preedit through `App::cancel_composition`, calls
  `discardMarkedText` and emits nothing to any new focus. The cancel callback therefore runs with
  the host composition already cleared. The cancel reaches the owner even behind a modal or while
  the window is locked.
  `TextInputHost::cancel_composition` carries it, and the AppKit host applies its effects.
- Active preedit updates emit `Event::ImePreedit` or `Event::ImePreeditRange`
  and suppress raw `Event::Key` events.
  `unmarkText` sends `Event::ImeUnmark` to an editor that published a mark.
  The editor accepts the document with its current selection so Edit commands
  use that selection. Editors without a published mark receive the text in
  `Event::ImeCommit`.
- Callback order stays intact when one `keyDown:` starts and accepts a composition. The preedit
  event, `Event::ImePreedit` or `Event::ImePreeditRange`, comes before `Event::ImeCommit` or
  `Event::ImeUnmark`.
- One press can buffer up to 64 plain insertion callbacks and 256 KiB of
  UTF-8 input in total. Empty and filtered input counts toward these limits.
  Exceeding either one wipes the buffer and aborts the press. Function-key
  scalars never enter the pending text.
- Before a document query or explicit edit, the driver checks buffered plain text
  again at the current insertion point. An accessibility action may have moved
  the caret since the first check. A refusal ends the press. Otherwise the
  driver delivers the text once and reads the updated document before converting
  the UTF-16 range. A query leaves shortcuts and control keys for key dispatch.
- Typed and marked text leaves its `WipeString` only inside `ImeDriverHost::with_ime`, and the
  events a step returns enter a wiping guard inside that same closure, so a host
  that unwinds before or after it runs the closure still wipes the text. `clean_typed_text` and
  the buffer of pending key text size their copies up front, so no growing buffer frees part of
  the text unwiped.
- Replacement ranges clamp to the focused document. `insertText:` with a range
  commits an `Event::ImeReplace`. A range on `setMarkedText:` stays provisional.
- `utf16_range_to_scalars` converts ranges for replacements, `firstRectForCharacterRange:` and
  `attributedSubstringForProposedRange:`, expanding nonempty ranges outward to scalar boundaries
  while keeping empty ranges empty.
- Fields without published text receive no `ImeReplace` and report `{NSNotFound, 0}` from
  `selectedRange`. `markedRange` always agrees with `hasMarkedText`, falling back to the caret or
  `0` with the composition's UTF-16 length when the snapshot lacks a nonempty `marked_range`.
- `selectedRange` and `markedRange` return UTF-16 document offsets.
  A selection inside a mark keeps both endpoints. They are relative to
  the new mark in `setMarkedText:` and to the document in `selectedRange`.
  `attributedSubstringForProposedRange:actualRange:` borrows a slice through
  `with_substring`. The native host releases its state borrow before building
  the `NSString` so AppKit can call back. The ordinary field's temporary
  document wipes its text when the query ends.
- `firstRectForCharacterRange:actualRange:` accepts a zero-width caret, writes the clamped
  `actualRange`, returns the first line's rectangle for multi-line ranges, and falls back when a
  cell or union rectangle overflows finite `f32` bounds. In a single-line
  field a hidden carriage return or newline occupies a cell on that line.
- `characterIndexForPoint:` converts screen coordinates to the view and returns the UTF-16 offset
  of the hit character rectangle, or `NSNotFound`. A point outside the visible
  text area cannot hit a character that scrolled out of view.
- For Enter and Space, the driver passes AppKit's repeat flag to
  `App::allow_key_down` after key admission. This blocks a held key from
  activating another control in single-press mode, including the navigation
  rail, status bar, table body and column headers. A repeated Enter cannot
  submit a newly opened width editor. Menu key equivalents use the same rule
  even while a text field has focus.
- Function-key scalars in `U+F700` through `U+F8FF` never produce `Event::Text`.
- `doCommandBySelector:` keeps key-based command routing, so custom macOS key bindings have no
  effect.

## Security

- While the focused node is a `SecureTextField`, `keyDown:` skips `interpretKeyEvents:`, discards
  any active composition, and delivers an `EventBatch` of `Event::Key` and printable `Event::Text`.
  `run_key_down` hands the event's characters to the plan only when `press_types_text` judges the
  key code and modifier flags as typing, so a shortcut or a named key other than Space adds no
  `Event::Text`, also when it does not translate or when its repeat reports a character.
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
  named key sends no `Event::Text`.
- Secure key admission is decided once, at the press, and recorded on the press. `app_keys.rs` makes
  the one tracker call for every keyboard entry point. Admission reads a `KeyPress` from the event
  itself: the key code, the modifiers from `modifierFlags` and `isARepeat`, never the translated
  character. `keyDown:` plans the press first, then `admit_key_down` reconciles Carbon and judges a
  fresh press once. `press_types_text` counts every key without Command or Control as typing unless
  it is a named key other than Space, so a dead key or a key with no ANSI character needs confirmed
  secure input too; the press's direct secure batch must also pass `filter_direct_batch`. The
  verdict and the event's modifiers are stored on the press by `SecureKeyTracker::admit_press`; a
  refused batch drops there, wiped. A menu key equivalent never reaches `keyDown:`. Every menu item
  the app builds therefore targets `OFWMenuTarget`, which passes `NSApp.currentEvent` and the item's
  action to `run_menu_action`. That function makes the same tracker call when the event is a
  key-down and runs the action only if the press is admitted, inside a `keyDown:` bracket as a
  nested `keyDown:` runs, so the command stops every event batch in flight and aborts a press it
  interrupts. With the window closed the action runs alone. A mouse choice, or any other event, runs
  the action outside any bracket and records nothing; the event type is checked before any key-only
  selector. `run_menu_action` and `HeadlessA11y::choose_menu_item` are `unsafe fn`s whose callers
  pass null or a live `NSEvent`; a `compile_fail` doctest proves safe code cannot call the headless
  one. A menu key equivalent is judged by its key code and modifiers alone, so one that translates
  to no character fails closed. `keyUp:` calls only `SecureKeyTracker::follow` with
  `KeyFollow::Release`, for every release, also one whose key no longer translates, so the release
  always ends its press; only a translated release is dispatched.
- AppKit can deliver a key equivalent to a menu item in these places, and each one makes the tracker
  call: a menu bar command (`menuBarItemChosen:`), a standard action (the target answers the
  action's own AppKit selector, such as `performZoom:`, then forwards it to `NSApp` or the responder
  chain with `sendAction:to:from:`), and a context menu item (`contextMenuItemChosen:`). AppKit
  inserts items of its own that never reach the target, such as the window list and the window
  tiling items in the Window menu, Start Dictation and Emoji & Symbols in the Edit menu, and the
  Help menu's search field. Their presses go untracked. A repeat with no record still drops while a
  secure field has focus, so the one gap is a shortcut pressed in a secure field whose key, held
  after its modifiers lift, repeats into a plain field that gained focus. That key typed nothing
  into the secure field. A key equivalent that the menu tracking loop of an open context menu takes
  is tracked only if AppKit then reports that key-down as `NSApp.currentEvent`; otherwise it runs as
  a mouse choice.
- `secure_keys.rs` holds `SecureKeyTracker`, which tracks physical `keyCode` values for secure
  presses, with the modifiers each held and whether it was admitted. `follow` judges a repeat
  and a release by that record alone and never reads live Carbon state: each follows its press
  only if the press was admitted, the secure field where the key went down still has focus, the
  focus generation has not moved, and it holds no Command or Control the press did not hold. A
  repeat must also keep the Command and Control the press held, so it neither turns typing into a
  shortcut nor a shortcut into typing. A release may lack them, since the user can lift a modifier
  first. So a press that unconfirmed secure input refused stays refused when Carbon confirms
  while the key is held, and a shortcut's release still reaches the field it went down in. Carbon
  cannot turn off while a key is held without a blur, a deactivation or a focus change, and each
  of those advances the generation, so a recorded admission never outlives its protection. The
  focus generation advances on every `App::focus_changes` step, window blur, app deactivation and
  panic recovery. So an AppKit auto-repeat `keyDown:` (`isARepeat`) of a tracked key dispatches
  only in its own field, and holding Backspace in a password field repeats. Once focus has
  changed even once since the press, neither its repeats nor its `keyUp:` dispatch, wherever focus
  now rests, even back in the same field or in a remounted widget that reuses its node id. The
  tracking stays until `keyUp:`, so a held key neither types into another field nor leaks its
  release. A refused repeat's batch drops wiped. A fresh press after `keyUp:` types normally, and
  a fresh press in a secure field replaces a stale or refused entry left by a release that
  AppKit swallowed. Window blur, app deactivation and panic recovery keep the tracking; only
  window close clears it. A key that went down outside secure focus has no tracking. While focus
  is secure, its auto-repeat and its `keyUp:` drop, and the repeat records nothing.
- `secure.rs` holds `SecureInputState`, initialized from `NSApplication.isActive`. It reconciles
  desired secure-input state from focus, key-window, app-active and open flags against confirmed
  Carbon state in `secure_mac.rs`.
- Direct secure typing stops while `EnableSecureEventInput` is unconfirmed: `allows_direct_event`
  refuses a press that types text or a character or space key without Command or Control, and
  its repeats and release follow that refusal. `deliver_direct_secure` delivers only batches that
  admission let through and filters nothing again. Failed `DisableSecureEventInput` calls
  schedule bounded main-thread retries through `OFWAppDelegate`.
- `app_effects.rs` validates window, lock, key-window, app-active, modal-scope and paste-target
  eligibility before reading `NSPasteboard`. It revalidates after the read and wipes the string on
  any change. `Role::SecureTextField` paste stays fail-closed until `ofw-ui` publishes paste
  eligibility on `A11yNode`.
- `EffectBatch::from_step` captures transient mid-step locks across `sync_focus_state`, and
  `run_effect_batch` stops trailing effects and clears the menu opener when a popup locks or closes
  the window. Until the batch exists, a step's effects sit in `WipeEffects`, so a composition
  cancel that unwinds still wipes their clipboard text. Panic recovery and the `TextInputHost`
  implementation on `App` drop the effects they do not run through `WipeEffects` too.
  `run_effects` puts the effects in their batch before it asks the host for secure focus and lock
  state, so a query that unwinds still wipes their clipboard text. `run_effect_batch` asks for
  the lock state and the lifecycle generation before it takes the next effect out of its guard.
- `effects.rs` records whether a `SecureTextField` held focus before or after `App` produced an
  `EffectBatch` and drops `AppEffect::Clipboard` as a second guard behind `ofw-ui`, keeping that
  event-time check across nested context-menu run loops.
- `ImeState` implements `Debug` by hand and prints `..` for marked and pending text, and `ofw-ui`
  omits `text` from secure snapshots.

## Menus

- `menu_bar.rs` builds the default macOS menu bar with App, File, Edit, View, Window and Help
  menus.
- `native_title.rs` gives windows, menus and menu items a bounded visible title and a separate
  spoken label and title. Both come from `ofw_ui::presentation_label`.
- Only the built-in menu bar carries `MenuAction::Standard` and `MenuAction::MenuBar` actions.
- Every item targets `OFWMenuTarget` in `menu_target.rs`. A standard item keeps its AppKit
  selector, which the target answers and forwards to `NSApp` or the responder chain after key
  admission, while `MenuBar` items invoke `menuBarItemChosen:`.
- The host handles the three View text size commands directly after key admission.
- Cut, Copy, Select All and Settings send `⌘X`, `⌘C`, `⌘A` and `⌘,` as `Event::Key`, while Edit
  Paste sends `Event::Paste` when the pasteboard holds text. An eligible paste whose pasteboard
  lists no string type reads as empty text, so it still commits marked text. A pasteboard string
  that cannot be read, because it never arrives, as when its provider times out, or because it is
  past the 16 MiB copy cap or holds an unpaired UTF-16 surrogate, refuses the paste: the command
  never runs, and marked text stays. Every Edit menu command commits active marked text first,
  matching `unmarkText`. A press can refuse that commit, as during an aborted outer `keyDown:`.
  Marked text then stays, and the command delivers nothing.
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
  `NSPasteboardTypeString`. A read tells a pasteboard that lists no string type, `Ok(None)`, from a
  missing pasteboard, a listed string that `stringForType:` does not return and a string it cannot
  convert, `Err(PasteReadFailed)`. It checks the listed types before it reads the string, and it
  reads `changeCount` before and after both probes: a read during which the pasteboard changed
  owner gives `Err(PasteReadFailed)`, and the string it got drops wiped. A unit test drives
  `read_consistent` with a pasteboard double whose owner changes during the string read.
- `AppEffect::Clipboard` writes the string to the pasteboard unless `ofw-ui` or `EffectBatch`
  recorded secure focus for the event that produced the batch. The string is wiped after the
  write, when the guard blocks it, when the batch is dropped unrun, when a host unwinds with
  effects still queued and when a step unwinds or a host discards effects before any batch exists.
- Edit Paste and `⌘V` send `Event::Paste` with the pasteboard string, send nothing when the
  pasteboard is empty, and never send `Event::Text`. `menu_command_event` and `menu_action_event`
  wipe pasteboard text that a command other than a non-empty paste leaves unused.

## Accessibility

- `a11y/map.rs` and `a11y/tree.rs` map all 34 toolkit roles, screen frames, announcement priorities
  and one reciprocal effective hierarchy without `unsafe` code. In-canvas `Role::Dialog` and
  `Role::AlertDialog` map to `AXGroup` with `AXDialog` and `AXSystemDialog` subroles. `tree.rs`
  prunes `INACCESSIBLE` containers, attaches under its owner each `relations.owns` target that the
  physical walk from the root does not reach, and defines modal scope. The modal scope holds the
  last `MODAL` node and its physical and owned descendants, never a physical ancestor of the
  modal. Effective focus is the active descendant or, when the tree hides that descendant, the
  focused container. `map.rs` applies root clipping during hit testing and prunes clipped
  subtrees.
- `a11y/runtime.rs` registers `OFAccessibilityElement` on `NSAccessibilityElement`, adds the
  `_ofw_node_id` ivar and attaches the `NSAccessibility` protocol. `enable_protected_content` caches
  only a successful `YES` from `NSAccessibilitySetMayContainProtectedContent` so earlier failures
  retry.
- `with_live_node` checks object class, open unlocked state, effective-tree membership and
  `state.a11y.element(id) == this`. Retired proxies zero `_ofw_node_id` so reused node ids never
  revive stale proxies.
- `a11y/bridge.rs`, `a11y/bridge_alloc.rs`, `a11y/bridge_sync.rs` and `a11y/bridge_target.rs`
  allocate, retain, release, revalidate and post strictly outside `STATE` borrows and serialize
  sync plans so re-entrant syncs never overlap. Before each post, `bridge_target.rs` checks the
  live snapshot again. A stale host, sync generation or lock aborts the plan. A target that left
  the effective tree, a secure-field content notice or a focus notice for a node that no longer
  holds focus skips only that post. A sync that hits its pass limit keeps its dirty flag for the
  next sync.
- Any host step that saw a lock, even one that ends unlocked, retires every element and keeps the
  bridge's locked flag. A step that ends unlocked leaves its events queued, and the next unlocked
  sync posts them. A step that ends locked drains its events and only acknowledges its destroyed
  nodes to `App`, so events do not pile up while the window stays locked. The next unlocked sync
  then rebuilds the elements, posts `AXLayoutChanged` and the queued events, and always re-announces
  focus, on `NSApplication` when nothing has focus.
- `a11y/canvas.rs` verifies `state.view == this` on every view callback. `HeadlessA11y` requires
  the main thread, refuses replacing live `AppState`, suppresses live side effects and marks closed
  on drop.
- `a11y/allowed.rs` uses an explicit selector allowlist that denies unrecognized inherited text and
  action selectors, modal-ancestor mutations and unsupported `AXColumns` aliases. Rows, list
  items, cells, row headers, menu items, radio buttons and direct buttons of a navigation group
  answer `isAccessibilitySelected`. The selector gate, selected children and queued notifications
  use the same parent in `EffectiveTree`. The rail's selected child is the open destination.
  Arrows move the highlight independently. A change of destination posts one
  `AXSelectedChildrenChanged` on the group.
- `a11y/custom_action.rs` registers `OFWCustomAction` to dispatch custom actions by stable token
  and `item.id` instead of localized name, and adds a toggle-selection action on press-and-toggle
  rows. Nodes that offer `scroll_to` also get **Scroll to visible**. It dispatches
  `A11yAction::ScrollTo` for the current target. `a11y/action_tokens.rs` keys tokens
  by node and action kind to distinguish these actions from widget actions.
  A bridge sync ends a token when its node stops offering the action
  or no longer passes the check that gates `accessibilityCustomActions` (effective tree, enabled,
  modal scope), so an old `OFWCustomAction` stays inert after the action or its hidden container
  comes back, once a sync saw it gone. A token survives a hide and a return between two syncs, and
  every perform checks the live node, its eligibility and its current actions again.
- `a11y/element.rs`, `a11y/element_set.rs`, `a11y/element_state.rs` and `a11y/value.rs` expose
  plain `TextInfo` values, bounded `setAccessibilityValue:`, normalized radio selection and
  `accessibilitySelectedChildren`. A radio's explicit Boolean value decides its selection, as it
  decides its value.
- `ofw_ui::spoken_text` expands substitutions in names, custom actions, titles, descriptions,
  text values, value descriptions and announcements. An escaped line feed becomes “line feed”.
  A label's escaped opening bracket becomes “left square bracket”. Typed `[LF]` stays literal.
  Editable values and values shared with `TextInfo` use one visible character per scalar.
  Hidden formatting becomes `◊`. UTF-16 ranges refer to that filtered string. A separate
  summary, such as a long warning's short value, gets speech expansion.
- `a11y/exposed.rs` supplies the values for both native getters and notification comparisons.
  The bridge compares spoken descriptions and values as well as the filtered range text.
- `Role::SecureTextField` reports `AXSecureTextField` and `isAccessibilityProtectedContent` as
  `YES`, returns `nil` for value and text getters and blocks every text selector and selection or
  value notification. This is a deliberate choice: a caret offset or selection range in a password
  field gives its length, since typing moves the caret one place per character and leaves it at
  the end. So a secure field posts no `AXSelectedTextChanged` for caret or selection events, and
  `accessibilitySelectedTextRange` returns `NSNotFound`. Its role, name, focus, required and
  invalid states still reach VoiceOver. `doc/design/wallet-accessibility.md` specifies the same:
  a secure field posts no caret or selection-offset notices.
- `a11y/table.rs` and `a11y/table_item.rs` retain `this` across `ScrollToRow`, exclude empty status
  rows from data rows, check nonempty bounds for `AXVisibleRows` and expose
  `accessibilitySelectedCells`.
- `a11y/text.rs` and `a11y/text_geom.rs` support CRLF, CR and LF lines, composed grapheme clusters,
  clip intersection and bounded range frames without whole-node fallback on empty geometry.
  `setAccessibilitySelectedTextRange:` widens a caret or selection to composed character
  boundaries, so it never splits a base character from its marks.
- `a11y/notify.rs`, `a11y/notify_state.rs`, `a11y/notify_value.rs` and `a11y/notify_sel.rs` diff
  effective focus (targeting `NSApplication` when cleared), exposed values, logical row counts,
  container selections and layout geometry with `AXUIElementsKey`. `AXValueChanged` posts only
  for a node exposed in both syncs whose exposed value differs, whether an event named the change
  or not, as when a node gains or loses its text. The value counts what `accessibilityValue`,
  `accessibilityValueDescription`, `accessibilityMinValue` and `accessibilityMaxValue` expose,
  and the `TextInfo` text the string-for-range getters read, each on its own. A description, a
  range limit or text behind an unchanged explicit value that changes alone posts too. A column
  header exposes no `AXValue`, only a description and limits, so a change of those posts
  `AXValueChanged`, while a change of its sort direction only adds it to the `AXLayoutChanged`
  elements. A node that enters or comes back into the tree, as the controls
  behind a closed modal do, gets the layout notice and no value notice. The first sync, at
  startup or after an unlock, has no previous values: it posts `AXValueChanged` for each queued
  value or text event, also one that removed the value, and for a queued state event only when
  the states set the value, as a check box's do, but never for a column header, whose queued
  value event most likely names a sort. A container that enters the tree with
  nothing selected posts no selection notice, also when a selection made and undone before the
  sync left its events queued. A table's selected rows and cells are the ones
  `accessibilitySelectedRows` and `accessibilitySelectedCells` list, its physical data rows and
  their cells, so an owns relation alone posts no selection notice. A queued selection event
  names the table only for a data row of that table or a cell or row header that one of its data
  rows holds directly, so a header row or a row header outside every data row posts no table
  selection notice when it is selected or deselected. A node whose bounds,
  effective parent, clip or sort direction changes joins the `AXLayoutChanged` elements, and so
  does the surviving parent of a removed node.

## Example

- `examples/window.rs` shows a `Row` of coloured palette boxes and one focusable input box through
  `ofw_mac::run`.
- The ignored `opens_a_window` test in `tests/translate.rs` builds the `window` example first,
  spawns the built binary and checks its two-second run.

## Tests

- `tests/a11y_preferences.rs` runs the offscreen tests in `tests/a11y_preferences/`.
  `mod.rs` checks the workspace observer, rail selection and speech. `unwind.rs` checks cleanup
  after a failed first refresh. `reading.rs` checks focus and size limits.
  `titles.rs` checks AppKit titles and both Bigger shortcuts. `speech.rs` checks custom actions,
  literal brackets, text ranges and spoken value changes. `tests/text_size.rs` checks menu entries.
  `a11y/rail_tests.rs` covers ownership and nesting in the effective tree.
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
  suppression of trailing `Text`. `tests/event_batch.rs` also checks that a replacement that moves
  focus ends the composition it left behind, so the next field gets its first character.
  `tests/common` holds the shared `Probe` widget and `ProbeHost`.
- `tests/ime_document.rs` checks real text, selection, geometry and replacement
  after a materialized mark, a capped insertion on either flush path and an
  equal-length edit with identical display text. It also checks rollback after
  overlapping marked replacements.
- `tests/ime_cancel_blocked.rs` verifies that a composition discarded behind a modal or by a lock
  still cancels its owner.
- `tests/ime.rs`, `tests/ime_client.rs`, `tests/ime_ownership.rs` and `tests/ime_ranges.rs` verify
  composition ownership, preedit cancellation, Edit-menu commits, UTF-16 scalar expansion, range
  queries, hit-testing, NUL preservation and `U+F700` filtering.
- `tests/edit_command_batch.rs` verifies that a commit which turns the field secure, moves focus
  away and back or starts a nested composition stops the Edit command. It also covers the input
  context discard and a stale composition at the press. A commit that an aborted outer press
  refuses delivers no command. A paste whose pasteboard holds no text, or empty text, still
  commits the composition, and a paste whose pasteboard text cannot be read keeps it.
- `tests/a11y_map.rs` verifies all 34 role mappings, coordinate flips, priority levels, event
  notifications and hit-test subtree pruning on every target. Each fixture passes
  `A11ySnapshot::validate`.
- `tests/a11y_elements.rs`, `tests/a11y_isolation.rs`, `tests/a11y_table_text.rs`,
  `tests/a11y_hardening.rs`, `tests/a11y_semantics.rs` and `tests/a11y_semantics_text.rs` run on
  the macOS main thread with `harness = false` and query live `OFAccessibilityElement` proxies
  without opening a window. They cover table UAF retention, retired proxy non-revival, canvas
  isolation, selector allowlists, stable custom action ids, modal-owned hierarchy, status rows,
  capabilities, text geometry and unlock notifications. Their runner in `tests/common/a11y_main.rs`
  accepts libtest filters, `--exact`, `--skip`, `--list` and `--ignored`, ignores
  `--test-threads` and both `--nocapture` spellings, rejects unknown flags and prints
  libtest-style counts. `tests/runner_args.rs` tests that parser, which lives in
  `tests/common/runner_args.rs`. `HeadlessA11y::take_posted_notifications` returns the notices
  that reached live targets, and `HeadlessA11y::set_active` runs the same window and app
  activation helpers in `app.rs` that the window and app delegates run.
  `HeadlessA11y::set_app_active` runs the app helper alone, as when the window stays key, and
  `HeadlessA11y::set_window_key` runs the window helper alone, as when the app stays active.
- `tests/secure_key_repeat.rs` runs on the main thread with `harness = false`. It sends real
  `NSEvent` key presses to the headless view. It checks that a held Backspace repeats and releases
  in its own secure field, that auto-repeat stays dropped after focus leaves, after focus leaves and
  comes back, after a blur and after panic recovery, and that the release stays dropped after a
  return, a blur or a recovery, also when recovery leaves focus in the same field. A character
  press that unconfirmed secure input refused releases nothing, and a Control shortcut it let
  through still releases after Control lifts. `tests/common/ns_keys.rs` builds the key and mouse
  events and mounts the probe fields. It also checks that the repeat and the release of a key that
  went down in a plain field never reach a secure field that gains focus. Its blur tests start
  from an active host and assert both activation flags, so each blur is a real change.
  `tests/secure_key_codes.rs` runs the same way with `kVK_ISO_Section`, a key outside the ANSI
  table. It checks that a dead press under unconfirmed Carbon never types on its repeat, that a
  Command dead press never types on a repeat after Command lifts, with Carbon off or on, nor on
  a repeat that still holds Command and reports `§`. With Carbon confirmed, a Command press of the
  key that reports `§` types nothing. An F1 repeat that reports `a` with Option types nothing
  either. It also checks that a release that no longer translates still ends its press, and that
  a menu key equivalent that does not translate runs nothing.
  `tests/secure_key_admission.rs` runs the same way. It checks that a press refused while Carbon
  was off stays refused, in repeat and release, after `set_active(true)` confirms Carbon; that an
  admitted press ends at a blur of the app and window, of the app alone and of the window alone,
  each started from an active host; that a menu key equivalent chosen through
  `HeadlessA11y::choose_menu_item` is tracked, so its letter held after Command lifts never types
  into a field that gains focus; and that a mouse menu choice runs its command and tracks nothing,
  checked by a repeat and a release with no fresh press, which a tracked press would stop. Every
  check reads the typed text and its `Event::Text` count, not only the key events.
  `HeadlessA11y::choose_menu_item` builds the real item and has `NSApp` send its action to its
  target, with `current_event` reading the event the test passes. `tests/menu_key_routes.rs`
  checks the standard and context routes the same way: Zoom chosen by a key equivalent is tracked
  and reaches the `NSApp` delegate, the last stop of a nil-targeted action; a refused press never
  reaches it; a mouse choice does; a context item chosen by a key equivalent runs its command,
  which moves focus, and its key never follows into the new focus; and a context item chosen by
  Return inside a secure press, through `HeadlessA11y::script_context_choice`, runs its command
  and stops the press, so its trailing `Event::Text` never lands.
- `tests/key_wipe.rs` installs its own global allocator, which searches every block freed during
  a run for the four bytes of a typed `Key::Char`. It checks that a dropped batch, a batch the
  secure typing filter refuses, and a delivered batch whose key is handled free no typed key. A
  mutation that skips `Event::wipe_text` still passes, so the volatile stores alone clear the key.
  Run it optimized too, with `cargo test --release --test key_wipe`.
- `tests/batch_wipe.rs`, `tests/step_wipe.rs`, `tests/ime_driver_wipe.rs`, `tests/paste_wipe.rs` and
  `tests/query_wipe.rs` install the global allocator in `tests/common/wipe_scan.rs`, which allocates
  nothing itself and runs two checks. The first tracks the buffers `secret_string` registered, which
  are live, fully initialized marker strings. When one is freed, on any thread, it compares the
  buffer with the marker and drops the registration in the same step. A test thread holds at most 8
  registrations, and one that needs more fails. `secret_is_live` reports a secret registered during
  the run that is not freed yet, one a step kept after it ended. The second check runs while
  `frees_unwiped_secret` runs, one run at a time, so a hit belongs to the run that saw it. Before a
  block freed on any thread goes back to `System`, it searches the block for the marker, which
  catches a plain copy dropped unwiped. The block is still owned at that point, and C's `memmem`
  reads it as `unsigned char`, so padding or spare capacity that Rust left uninitialized is no
  undefined behavior. Neither check sees a copy on the stack or in registers, a copy that is never
  freed or is freed after the run, or a copy wiped only in part. The host cases type into `Sink` in
  `tests/common/sink.rs`, a field that keeps and publishes no copy of the text, so no copy outlives
  a scan and turns up in another test's scan. `batch_wipe.rs` proves that the scanner sees an
  unwiped copy of a secret and a secret freed unwiped on another thread, that `EventBatch` wipes
  typed text on drop, on unwind and when secure filtering rejects the batch, that `run_effect_batch`
  and `EffectBatch` wipe clipboard text when written, blocked, dropped or left queued by an
  unwinding host, and that the `App` text input host wipes the clipboard text it discards. It also
  proves that `run_effects` and `run_effect_batch` wipe clipboard text when a host query unwinds,
  that menu commands wipe pasteboard text they do not paste, and that a text input host or an effect
  host wipes text it routes or drops. `step_wipe.rs` runs on the main thread with `harness = false`
  and proves the wipe when a composition cancel unwinds a step and when panic recovery discards a
  cancel's effects, and that neither keeps the text alive. `ime_driver_wipe.rs` counts the
  `with_ime` calls of a clean insert, preedit, flush, key-press end, commit and Edit command through
  `ProbeHost::ime_calls`. It then lets each of those calls unwind in turn, through
  `ProbeHost::ime_calls_before_panic`, once before and once after the call ran its closure, checks
  that the call unwound, runs the panic recovery, and proves that the driver wipes the text, that no
  secret stays live and that `ImeState` keeps no marked copy, which the scan never sees freed. Its
  field keeps and publishes no copy of the text. It also proves that buffered key text keeps the
  first fragment in its own buffer, then wipes and frees that buffer when the append outgrows it,
  that the key press then sends both fragments exactly and in order, compared byte for byte with
  a stack copy and wiped inside the scan, and that the scanner fails a test holding more secrets
  than it tracks.
  `paste_wipe.rs` proves that a pasteboard read whose paste token changed during the read wipes the
  text it read and keeps none of it. `query_wipe.rs` proves that `with_substring` lends the text and
  frees no copy of it: the field holds the marker between a prefix and a suffix, and the query asks
  for exactly the marker, so any copy of the requested slice holds the whole marker the scan
  finds; the lent slice has the address and length of the snapshot's own text there, so a lent
  copy fails even when it is wiped. It reads a snapshot taken
  before the scan, since the scan would see the clone `App::a11y_snapshot` drops. `step_wipe.rs`
  also checks that the native substring callback returns the text and the actual range it lends.
- `tests/validated_wipe.rs` checks that refused field and driver edits release no
  unwiped text, including direct accessibility edits on disabled or read-only fields.
  `tests/mac_hardening_ime_edits.rs` checks that a refused replacement clears even
  the previous mark and leaves nothing for `unmarkText`.
- `tests/mac_hardening.rs` verifies keystroke wiping, pasteboard checks and Carbon failure gating.
  `tests/secure_key_tracker.rs` checks that a secure repeat keeps its press's Command and Control,
  that a release drops after a focus move, a role change, a field change or an added modifier,
  each on its own, and that a refused press neither repeats nor releases until a fresh admitted
  press replaces it. `tests/paste_modal_scope.rs` checks on validated snapshots that a
  paste reaches a field inside the modal or owned by it, and no other field, and that a modal
  owning its own ancestor does not widen the scope. `tests/mac_hardening_ime.rs` and
  `tests/mac_hardening_lock.rs` verify IME re-entrancy, blur abort, `max_chars` reconciliation,
  UTF-16 replacement after refusal, transient locks and scroll direction.
  Recovery still cancels preedit if a widget panics during a commit.
  `tests/mac_hardening_ime_edits.rs` drives a host that syncs after every event and checks that
  marked text with no focused owner, in a full field or in a field that turns read-only or not
  editable ends, that a replacement of the marked range commits in a field without `TextInfo`
  while any other range, also one with the marked length and another start, ends the composition
  and inserts nothing there, even after a later `unmarkText`, that an editable field without
  `TextInfo` keeps and commits its composition, also when it sets its text through an action, and
  that a finished commit forgets its owner. `tests/headless_activation.rs` runs on the main thread
  with `harness = false` and checks that `HeadlessA11y::set_active` cancels a composition and sends
  both `FocusWindow` events, and that app deactivation alone, with the window still key, cancels it
  too. Each test activates the host first, since it starts inactive, and reads
  `HeadlessA11y::is_window_key` and `is_app_active` after every step.
- The ignored `voiceover_sees_the_demo` test in `tests/a11y_voiceover.rs` launches the `window`
  example and queries `AXWindows` through `ApplicationServices`.
- Unit tests in `objc.rs`, `cg.rs`, `view.rs`, `a11y/runtime.rs`, `a11y/notify_tests.rs`,
  `a11y/notify_diff_tests.rs`, `a11y/notify_role_tests.rs`, `a11y/bridge_tests.rs` and
  `a11y/bridge_target_tests.rs` verify
  `NSString` NUL round-trips, panic catching, sRGB blitting and `acceptsFirstMouse:`. They also
  verify foreign-object rejection, secure notification scrubbing, value, focus and layout
  diffing, unlock event delivery and token pruning for hidden nodes. `a11y/notify_role_tests.rs`
  checks that a queued selection of a stray row header or header row, selected and deselected,
  names no table, and that a data row and its cell still do. `a11y/bridge_target_tests.rs`
  checks that each post is checked again at delivery against the live effective tree, secure
  fields and the live focus. The notification tests build their snapshots through
  `a11y/notify_fixtures.rs`, which checks each fixture with `A11ySnapshot::validate`, and the
  delivery tests validate theirs too.
