# ofw-ui

This page covers the core of the wallet's GUI toolkit in `wallet/crates/ofw-ui`. The crate lays
out widgets in logical points, routes keyboard and pointer input, manages focus, paints frames
through `ofw-raster` and `ofw-font`, and publishes an immutable accessibility tree snapshot for
screen readers and tests. It depends on `ofw-raster`, `ofw-font`, `ofw-secret` and `sha2`.
It forbids unsafe code and runs without a platform window.

A signer will link this crate, and the default hasher seeds itself from the OS outside the
wallet's one randomness path in [decision 27](../decisions.md#27-never-our-own-crypto). The crate
therefore keeps its maps and sets in B-trees, and its `clippy.toml` bans the default-hasher types.

The design lives in [../design/wallet.md](../design/wallet.md) and section 2 of
[../design/wallet-accessibility.md](../design/wallet-accessibility.md).

## Geometry

`geometry.rs` defines `Point`, `Size`, `Rect` and `Padding` in logical points (`f32`).
`Rect::to_device` scales edges in `f64` before rounding into `ofw_raster::Rect`, so borders and
clips land on crisp device pixels at 1x, 2x and fractional display scales. An edge on half a device
pixel always rounds up, even when float noise puts it a little below the half, so neighbours that
share an edge in points also share it in pixels. The bias moves the rounding point to 63/128 of a
pixel, where layout fractions such as halves, thirds and sixths never land. An edge built to sit
exactly there can still split by float noise, and only layout in whole device pixels would end
that. Non-finite or negative dimensions clamp cleanly
and draw nothing.

## Events

`event.rs` and `menu_spec.rs` hold `Event`, `MouseButton`, `Mods`, `Key`, `Handled`, `Cursor`,
`MenuSpec`, `MenuEntry` and `AppEffect`.

- `Key` covers letters, digits and punctuation through `Key::Char`, plus `Tab`, `Enter`, `Escape`,
  `Space`, the four arrow keys, `Home`, `End`, `PageUp`, `PageDown`, `Backspace`, `Delete`, `Menu`
  and `F1` through `F12`. A widget that handles `Key::Char` gets no `Text` for that key press.
- `App::with_single_press_buttons()` consumes repeated Enter or Space key-downs
  for controls until key-up or window focus loss. A field can still type spaces
  and let an input method interpret Enter. A repeated Enter cannot submit a
  dialog through the field. Hosts must send both key directions and window
  focus events. Call `App::allow_key_down` before interpreting a press and
  `App::allow_key_equivalent` for a menu shortcut. A fresh press clears a hold
  whose release the input method consumed. Accessibility presses stay independent.
- `App::ime_text` gives the input method the focused ordinary field's raw UTF-8
  and scalar positions. `ImeText` takes its character bounds from the displayed
  cells and wipes its own text on drop. `ImeText::visible_bounds` limits point
  queries to the field's text area and the enclosing clip. Secure fields and
  locked windows return no document.
- Native hosts can call `App::refuse_ime_edit` before they buffer an insertion or change
  marked text. Pass the complete insertion and any replacement range in composed scalar
  coordinates. The app looks up the field that published the focused node,
  even if a wrapper declared the focus stop.
  Apply the returned effects and discard the native composition on refusal.
  An accepted preview leaves the edit to normal dispatch. `TextField::committed_preedit`
  distinguishes an explicit commit of unchanged text from a cancelled composition. The end of a
  composition always requests a layout, so a form can rebuild its drafts and hints.
- `Event::Paste` carries pasted text separately from typed `Event::Text`, so widgets distinguish a
  paste from individual keystrokes.
- `Event::MenuCommand` carries the chosen item identifier from a context menu opened through
  `AppEffect::ShowMenu`.
- `Event::ImePreeditRange` carries the selection within the new mark and an
  optional replacement range in the composed document. Both use scalar offsets.
  Without a replacement range, the edit covers the current mark or selection.
  The field limits both endpoints to the part of the mark it kept.
  It keeps the full provisional document separate
  from the committed value and selection. Another range can cross the old mark.
  Cancelling or refusing the edit drops the entire provisional document.
- `Event::ImeReplace` replaces a Unicode scalar `(start, end)` range in the focused field's text
  for input-method replacement and reconversion.
- `MenuSpec` describes menus, check items, radio items, separators and nested submenus in a
  platform-free structure for later drawn menus and native macOS `NSMenu` context menus.
- `AppEffect` carries `Redraw`, `SetCursor`, `Clipboard`, `Announce` and `ShowMenu` instructions
  back to the platform shell, and `ShowMenu` records the opening widget's `NodeId`. That id names
  the widget, not a node. The app sets it to the widget that opened or queued the menu, whatever
  opener a widget supplied. An event-time or queued menu drops when the build never completed the
  opening widget. `App::deliver_to_opener` sends the menu's commands to that widget alone, while it
  takes keys and the window isn't locked. A refused command runs nothing and gives no effects.
- `redact.rs` gives `Event`, `Key`, `A11yAction`, `A11yValue`, `A11yEvent` and `AppEffect` debug
  forms that print `..` in place of typed, pasted, replacement and clipboard text. `Announcement`'s
  `Debug` prints `text_len` and `priority` instead of the spoken string. The debug forms of
  `TextInfo` and of a snapshot still show a plain field's text, matching `to_json`. A secure
  field's announcements must never contain the field's contents.
- After a widget calls `EventCx::capture_pointer`, that widget holds the capture under the id it
  passes, and it alone gets each later move and the release in its own coordinates. `App` measures
  them from the widget's window origin at capture time, so a widget without an accessibility node
  gets the same points. A capture that starts on a press ends at the release of the same button. A
  capture that starts on another event, such as a move, ends at the release of the earliest button
  still held. With no button held, it ends at the next release. If the widget leaves the tree, even
  for one layout, the rest of the drag reaches no widget. When a capture ends on a matching-button
  release, an explicit release, window blur, keyboard focus moving away from the capture's focus
  stop, a modal blocking the widget, a window lock or a root change, `App` forgets held buttons on
  window blur and emits `SetCursor(Default)` when a non-default cursor was set. That reset wins over
  a cursor a widget chose during the same event. On window blur, modal block, focus move, window
  lock or root change, the widget gets no release. `EventCx::has_pointer_capture` reports whether
  the widget that asks still holds the capture under an id, so a drag ends when focus loss, a modal
  or a resize clears the capture. A widget whose id names the capture's id, but that didn't take the
  capture, never holds it.
- `App` resolves the cursor on every `Event::MouseMove`. Widgets that want a hover cursor set that
  cursor on each move. When no widget sets a cursor during a move outside a live capture and the
  current cursor isn't `Default`, `App` emits `SetCursor(Default)`. `App` emits `SetCursor` only
  when the resolved cursor differs from the current cursor, so repeated moves never flicker. The
  one exception follows `App::republish`, as the Rendering section says.
- Every `EventCx` effect and focus/capture query takes `caller: &dyn Widget` and checks
  `EventCx::runs_for(caller)`. `EventCx::runs_for` checks that `caller` matches the widget entered
  now by address, concrete `TypeId` and raw id. A container that calls a child's `event` directly
  never enters that child, so those effects and queries fail closed. `EventCx` uses a `Drop`
  guard around every entry to restore the entered stack and origin when a child panics.
- `event_wipe.rs` provides `wipe_string`, `Event::take_text` and `Event::wipe_text` to volatile-zero
  string buffers on `Text`, `Paste`, `ImeCommit`, `ImePreedit`, `ImePreeditRange` and `ImeReplace` events.
  `Event::wipe_text` also replaces the character of a `Key::Char` or `Key::Space` key event with
  `Key::Char('\0')` and clears its modifiers, as a best effort: this crate forbids `unsafe`, so
  those stores are plain, and the compiler may remove them. `ofw-mac` overwrites the same fields
  with volatile stores in its event guards. Named keys stay as they are.
  `app_wipe.rs` and `app_menu.rs` provide `App::handle_event_mut`, `App::deliver_to_mut` and
  `App::deliver_to_opener_mut`. All three wipe text, paste and IME buffers on return or
  unwind, even for ignored events. They also wipe typed keys for secure targets, locked
  windows, wipe requests and unhandled events on screens with secure fields. A secure widget that leaves the tree still counts as a secure target until
  `App::release_destroyed_a11y` releases its node, so late text to it is wiped and the set of
  retired ids stays bounded. This holds even when a plain widget now publishes on the retired id, as
  when a `TextField` replaces a `SecureTextField` on its id: `App::deliver_to_mut` refuses text sent
  to that id and wipes it, and the plain field takes typed text only through its focus. Give a plain
  field that replaces a secure one its own id. Each publish and each release also drop every retired
  secure id that names no node the bridge holds, such as a wrapper's id, an alias a reopened field
  left behind, or the id of a widget rebuilt fresh on the same secure key. `EventCx::dispatch_child`
  passes non-pointer events by reference without cloning string buffers.

## Layout

`widget.rs` and `event_cx.rs` define `Widget: Any` together with `LayoutCx` and `EventCx`.
`event_cx_enter.rs` enters a widget for an event and hands an event from a container to a child.
`pointer_capture.rs` records a pointer capture and moves pointer points into a widget's space.
`layout.rs`, `flex.rs` and `flex_axis.rs` provide `Row` and `Column` containers with `gap`,
`padding`, `CrossAlign` and per-child `flex` weights.

- Fixed children (`flex == 0.0`) measure first against the remaining main-axis space.
- Flex children (`flex > 0.0`) divide the leftover main-axis space in proportion to their weights.
  Each edge between two flex children snaps to a device pixel. The last flex child takes the rest
  of the space, so rounding never leaves a gap at the end of the row or column.
- `Row` and `Column` stay transparent in the accessibility tree unless a caller assigns a role and
  name through `with_a11y`. They act on no action, and never hand an action on their own node to a
  child.

## Focus

`focus.rs` holds `FocusManager`, tree-order focus collection and focus-ring rendering.
`App` chooses focus once per publish in `app_focus.rs`, after the build seals the tree, isolates
the top modal and offers fallback headings. The same rules apply on the first build.

1. A locked publish clears focus and drops that turn's requests. It preserves the last unlocked
   order and modal stack. An overlay that stays open keeps its return target, even when a dialog
   replaces its content. Closing during a lock spends the return. Closing on unlock can still use
   it. After a close and reopen, a new return requires an unlocked publish.
2. Try direct `App::set_focus` and accessibility focus first. Only the action publisher can
   supply the latter's direct stop. Next try callbacks in reverse call order, then pre-layout
   widget requests in reverse tree order. Unhandled Tab traversal follows. Post-layout widget
   requests run last, also in reverse tree order. Skip an invalid target and try the next one.
3. Walk closes above the surviving top modal, highest first. A new top blocks all old returns.
   Only a return bound to that exact top opening can take priority over its entry. With no
   modal left, consider the full old stack, including unbound returns. A dialog without an
   opener queues no return. A dialog that closes after a header has hidden it can still
   restore its visible opener on a plain screen, after the stacked returns.
4. Give a pending dialog or popup its entry stop when one is available.
5. Honor a popup's named clear only on a plain screen, after trying all valid returns.
6. Keep a surviving stop. If a focused control disappears inside the same dialog, try the next
   surviving control in the previous order, then the first control, then the heading.
   After a cover, lock, hidden turn, empty order or withdrawn heading, a dialog or popup
   without focus tries its entry again. A deliberate clear holds in the same active opening.
   Drop stale focus when no rule supplies a stop. Custom modal hosts choose their own child focus.

A return stays unbound until the first unlocked publish with a modal beneath the dialog or
popup. Record all openings beneath it then. Use the last unlocked generation where known,
since the same update may replace a covered review. If the previous focus order identifies
the stop's modal, only that opening qualifies. A close and reopen or a different target starts
a new binding. Hiding an open dialog or calling `set_content` preserves its own binding.
The new content gets a new generation, so an overlay above it cannot return to the new
review's approval button by reusing an id.

`EventCx` checks the running caller and its keyboard reach at the call. A valid callback request
survives removal of its source during layout. `Widget::take_focus_request` still returns
`Option<Option<NodeId>>`. The outer `None` means no request. The inner `None` requests a clear.
Each drain checks the widget's completed placement and keyboard reach in the corresponding build.
Pre-layout requests use the published build. Post-layout requests use the new build. A pre-turn
clear cannot suppress entry into a different modal.

A [focus reveal](../design/focus.md#scroll-reveal) starts at the widget that published the
stop. If a menu, rail or table header scrolls, rebuild the bounds before measuring its
containers. Reveal nested panes and dialogs from the inside out, then rebuild once if any
container scrolled. Each rebuild checks the lock, top opening, focus order and return owner
again. A new modal can take its own entry. Only the final tree contributes focus events,
the focus change count and the history of openings.

### Traversal and input

- `Tab` and `Shift+Tab` walk focusable widgets in tree order with wraparound, skipping disabled and
  inaccessible nodes. `Widget::focus_stops` lets one widget expose ordered stops, such as a table
  header row before its body. Each stop publishes a node with `States::FOCUSABLE`. A stop must name
  a node that its widget, or a widget below it, published. A stop on a node any other widget
  published locks the window, and a stop on a node no widget published takes no focus and no input.
  A widget declares a stop only when it holds the stop's publisher, so a stray stop never takes the
  input of the node it names, not even the composition cancel that passes the lock. Keys for a
  focused stop go to the widget that declares it. When two widgets declare one stop, the one higher
  in the tree takes its keys. A widget's stops take focus only while the widget takes keys, as the
  next bullets describe, so a stop never holds focus that takes no keys. When a modal node carries
  `States::MODAL`, traversal stays inside that modal subtree and the nodes it owns.
  Unhandled Tab steps through the order after layout. If its starting stop vanished, it scans
  the previous order in the requested direction for a survivor. With no starting point it takes
  the first stop forward or the last stop backward. A pending Tab never enters a different
  top modal, even one uncovered during layout. The top modal traps Tab even when disabled
  or left with no stops.
- The widget that owns the focused node receives keyboard, text, paste, menu-command, IME and
  window-focus events first, and unhandled events bubble up its ancestor chain. Each widget receives
  the window origin of its first published node, except for popup menus and modal dialog sheets.
  Both standard and alert sheets and popup menus receive the widget placement origin.
  A focused `SecureTextField`'s character keys and
  space bar without `Cmd` or `Ctrl`, `Text`, `Paste` and IME events never reach another widget. The
  rule covers presses and releases. Shortcuts with `Cmd` or `Ctrl` and keys that type nothing, such
  as `Enter`, `Tab`, arrows and `Backspace`, still bubble, so shortcuts and focus moves work.
  Keyboard-routed events skip every widget whose first published node is disabled or inaccessible,
  across focus delivery, ancestor bubbling and the root fallback. A widget's first published node is
  the first of its own nodes that the seal left in the snapshot. Keyboard-routed events also skip
  every widget that has no published node while it or a widget above it is secure, on every path. A
  widget whose nodes the secure field seal removed thus takes no keys. A paint-only widget beside a
  secure field still takes keys. `Escape` always runs deepest-first, so inner overlays close before
  outer dialogs. A widget therefore consumes `Escape` only to close an overlay it owns or while it
  holds focus.
- While a node carries `States::MODAL`, keys reach only the widgets inside the modal. A widget's
  region is that of the nodes it published. A widget is inside when the modal's scope holds all its
  published nodes. A node the widget hides inside the modal still counts as inside, so a hidden leaf
  inside a modal takes clicks. A widget takes keys only while its first published node is enabled
  and accessible. A widget that published no node, or whose nodes the seal removed, takes the region
  of its anchor, the node it was placed under. A sealed anchor, or none, is outside. A widget with
  nodes both inside and outside the modal routes pointer events but takes no keys. `app_reach.rs`
  decides this once for each publish, from the build's records. No ancestor gets a key the modal
  declines, `Escape` included. Pointer events, through `EventCx::dispatch_child` or a capture, also
  pass through the ancestors that route to the modal, but never reach a background sibling.
  `dispatch_child` hands a pointer event only to a child that routes the pointer, and any other
  event only to a child that takes keys. A secure field that forwards a key to its sealed child
  therefore hands it nothing. `dispatch_child` finds the child's slot in the list `children()` gave
  on entry, by address, concrete `TypeId` and raw id. It then checks the raw id of the record the
  build placed in that slot. A widget at no slot gets nothing, so a hidden twin on a listed child's
  id hears nothing. A container that changes its children during an event, and then dispatches to a
  moved child, gets nothing for that event.
- The widget that owns a modal publishes the modal node and handles `Escape` itself. The modal's
  ancestors stay in the accessibility tree without their actions. A widget that publishes a modal
  node places each of its children itself, with `build_child`. Leaving one to the toolkit locks
  the window, because the toolkit would place it under the widget's first node, inside the modal.
  A host may publish the modal node and place a background pane beside it. A widget in that pane
  sits outside the modal, with or without a node of its own.
- A widget that queues work through `take_effects`, `take_a11y_events` or `take_focus_request`
  stays reachable through `children_mut` until `App` drains its queues. A closed dialog that
  queues the focus return to its opener therefore stays among its host's children.
  The separate overlay walk reaches closed dialog content and hidden header actions. When
  either hides a published popup, the popup closes and offers its return in that publish.
  A hidden child still takes no input and contributes no ordinary widget requests.
- `App::focus_changes` counts focus moves and clears, including moves between two stops of one
  widget and the loss of a stop that leaves the focus order. `A11ySnapshot::is_secure_focus` holds
  while the focused node is a `SecureTextField` or the snapshot is locked. A change in secure
  focus counts even when the focused id stays the same. Opening, closing or replacing the active
  modal on the same secure focus id counts even without a focus event. A lock and an unlock
  each count, even without focus. Changes that coincide in one publish count once. A platform
  layer compares the count before and after a dispatch, so focus that leaves and comes back
  across publishes still counts.
- Composite widgets keep keyboard focus on the container and name the active child through
  `relations.active_descendant`. A table refresh that preserves the active row key keeps focus
  silent. Removing that key can emit `ActiveDescendantChanged` while the table keeps focus.
- `paint_focus_ring` draws a 2-point outer ring and 1-point inner separation ring on top of the
  painted tree, using navy and white on light surfaces or glacier and navy on the side rail.
  `PaintCx::is_focused` agrees with `EventCx::is_focused`: the focused node's keys must go to the
  widget painted now, or to a widget below it. `PaintCx::paint_child` finds the child's record by
  its slot among `children()`, matching address, concrete `TypeId` and raw id. It records the
  child's rect as the ring only when the child's id names the focused node and the child's record
  owns that node. An ancestor whose id names a descendant's node never takes the ring. A widget
  whose id differs from its node gets the ring from the node's bounds. A container therefore paints
  each child through `paint_child`, because the ring and `is_focused` follow the records only along
  that path. A child painted directly paints as its container. The children it paints in turn find
  no record, so they paint as if they held no focus. `PaintCx` uses a `Drop` guard around every
  scope to restore the painting stack, origin and canvas clips on exit or panic. Each scope
  enforces a clip floor so a child cannot pop an ancestor's clip.

## Theme

`theme.rs` holds the light palette tokens, typography sizes (`TextStyle`), corner radius, target
metrics and WCAG 2.2 contrast helpers (`relative_luminance` and `contrast_ratio`).

- Status colours follow the accessible palette from
  [../design/wallet-accessibility.md](../design/wallet-accessibility.md), with muted green at
  `#2F6B4F` (`6.29:1` on white) and amber at `#8A5200` (`6.39:1` on white).
- `Theme::text_scale` scales every logical font size cleanly so text reflows instead of blurring a
  magnified buffer, and `Theme::reduced_motion` records the motion preference.
- `Theme::with_text_size_action` applies `Bigger`, `Smaller` or `ActualSize` to the wallet reading
  size. It clamps to 100% through 200% before moving to the next ten percentage point step in
  the requested direction. `Restore(factor)` rounds the saved scale to the nearest step in that
  range. Both app construction and `App::set_theme` replace a non-finite scale with 100% before
  laying out widgets.

## Accessibility

`access.rs` and its private submodules (`access_id.rs`, `access_id_alias.rs`, `access_released.rs`,
`access_role.rs`, `access_meta.rs`, `access_state.rs`, `access_action.rs`, `access_text.rs`,
`access_tree.rs`, `access_builder.rs`, `access_builder_finish.rs`, `access_builder_place.rs`,
`access_record.rs`, `access_record_match.rs`, `access_reach.rs`, `access_validate.rs`,
`access_relations.rs`, `access_diff.rs`, `access_diff_equal.rs`, `access_diff_text.rs`,
`access_json.rs`, `access_json_event.rs` and `json_writer.rs`) implement the schema from section 2
of [../design/wallet-accessibility.md](../design/wallet-accessibility.md). `access_builder.rs` holds
`A11yBuilder`, which also records the widget that publishes each node. `access_builder_place.rs`
places each widget of the tree, and `access_builder_finish.rs` puts back what `add_leaf` gave each
node when the build ends. `access_reach.rs` plans the seal.
`access_id_alias.rs` resolves an id a widget holds to the id its node carries now.
`access_diff_equal.rs` tells whether a snapshot changed, its lock included.
`access_escape.rs` escapes untrusted labels for accessible names, values and descriptions. Paint
shows each character it cannot show faithfully as `◊`. `a11y_name` gives it a token such as
`[U+202E RLO]` or `[LF]`. A literal `[` becomes `[U+005B]`, so each `[` in a name starts a token the
escaper made and no label text can pass for one. `a11y_name` writes directly into one result string. It applies the cap after escaping
and cuts only between whole tokens, ending a cut label with the token
`[label truncated, full sanitized label available]`, which no label can spell. The whole name holds
the cap, also when the prefix leaves no room for the notice: the prefix is cut too, and a cap
shorter than the notice cuts without one. The trusted prefix holds no `[`, which a debug assertion
checks, because the label could close it into a token the name never held.

`A11yText` in `access_escape/text.rs` carries the text and the byte ranges of its substitutions
together. Names, descriptions, custom actions, textual values and announcements use this type.
Use `.into()` for plain strings and `A11yText::join` to compose sanitized parts. Converting back
to a string drops the substitutions. The serialized snapshot keeps its original spelling.
An incoming `SetText` value can hold a rejected edit. The last owner of the shared
text buffer wipes it on drop. The display filter checks the input without copying it.

The table in `access_escape/speech.rs` gives fixed speech to controls, bidirectional formatting,
invisible marks and the opening bracket. `spoken_text` reads a generated `[U+202E RLO]` as
“right-to-left override”. The same brackets typed as plain text stay literal. Other escaped code
points use one hexadecimal digit at a time, with Alpha through Foxtrot for A through F.
`presentation_label` prepares both the visible and accessible forms for native controls.
A custom widget's `TextInfo` reaches the snapshot as the widget supplies it. The macOS bridge
filters hidden scalars from the strings it hands to accessibility clients, separately from the
text that input methods read.

Paint and speech keep a combining accent with its base at each label cap.
Painted labels, accessible names, table cells and identifier parts keep a whole run of
marks with the base. This includes the Japanese voicing mark U+3099 and the Devanagari
vowel sign U+093E. If the run cannot fit, the cut moves before its base.
`access_escape/marks.rs` covers Unicode 17 marks and the `Extend` and `SpacingMark`
grapheme break classes. These checks apply to the sanitized text.
When a line needs an ellipsis, `fonts::ellipsize` also keeps the pair together.
It checks the width again because an accent can change the kerning before the ellipsis.
Transaction identifiers use the same rule on both sides of a middle ellipsis,
even when a fallback glyph gives an accent its own width.
The same rule covers live announcements and the full signer title, including its prefix.
Paint and speech test blank labels before truncation. A run of spaces of any length takes
the empty fallback. Controls and line separators still have a visible replacement. A blank
table status leaves the data rows available. A row or column with a semantic role that
requires a name uses the role name when its supplied label is blank.

Built-in widget names, field hints, status and recovery text, labels, dialog descriptions,
menu shortcuts and table cells use this rule. Names, backend fields, wallet labels, sighash
types and warnings each get up to 160 scalars. Live warning details get 80. A column width
prompt allows 120 for the column name and a dialog description allows 512. Editable text and
read-only transaction identifiers keep one display scalar per source scalar in both the value
and `TextInfo`, so selections and character bounds keep their offsets.

- **Identifiers.** `NodeIdMap::id_for_key` maps persistent `A11yKey` widget and model keys onto
  stable `NodeId` values starting at `1`. Kinds and names that start with `ofw-ui:` belong to the
  toolkit, and no application key uses that prefix. When a node leaves the tree, `App` emits
  `A11yEvent::Destroyed` and reserves the retired identifier until `App::release_destroyed_a11y`
  confirms bridge cleanup. A retired number is never published again before its release. A key has
  at most one live id. Every unreleased retired id of a key resolves to that live id. So does each
  released id of the key that the map still records. A widget that caches any id of its key
  therefore matches the key's node. A focus stop or an `owns` entry that names such an id names that
  node too. A widget's id never decides which nodes it owns. When a key has no live id, `id_for_key`
  takes back a released id of the key, and else gives the key a fresh id. A widget built on a
  retired id of a key gives the key a live id the same way. A released id of a key that has no live
  id becomes the key's live id when a widget builds on it. An id without a key gets the toolkit's
  model key `ofw-ui:keyless` for it when it retires, so it follows the same rule. An id retired
  twice keeps one live id, and every earlier id of its node resolves there. Once released, a
  returning widget key or one of the 4096 newest released model keys reclaims a `NodeId` it held. An
  older forgotten model key gets a fresh id. `NodeId::next` allocates monotonic dynamic IDs from a
  separate high range so dynamic IDs never collide with persistent map IDs. The map reserves every
  id a build passes through, even one from another map. It therefore never hands that number to a
  later node of the build. `App` reserves each widget's id, focus stops and `Widget::published_ids`
  before layout and again right before each build, because layout can show a child such as a header
  action. `SideRail` lists its item ids through `published_ids`. A kept child that `children` leaves
  out while hidden publishes its ids once it shows, so its parent lists them there through
  `subtree_ids`: a closed dialog lists its heading and its whole content, and `Header` and
  `SignerTile` list an action that layout hid. No other node takes one of those ids first.
  `App::id_for_key`, `EventCx::id_for_key`, `App::set_root` and `App::update_root` keep widget
  rebuilds synchronized with the identifier map.
- **Lock.** Each node in one build gets its own id. A relation and a focus stop name a node by its
  id, so they can't tell two nodes on one id apart. A build is ambiguous when it assigns an id that
  it already assigned, either the given id or the id that one resolves to. It is also ambiguous when
  its seal would remove the snapshot root or a `MODAL` node. The duplicate node gets a fresh id, so
  the build stays a valid tree. That check reads the identifier map without changing it. A build is
  ambiguous too when two widgets in the widget tree have ids that resolve to one live id after the
  build. That check walks the whole tree through `children()`, built or not, so a widget below a
  caught build panic counts too. The same whole-tree walk locks the window when an unplaced widget
  declares a focus stop on a published node. Where no walk along the build's records reaches a
  widget, the
  toolkit names it by its id: as a menu's opener and as the holder of a pointer capture. Two widgets
  on one id would make each of those ambiguous. A child a container hands to `build_child`,
  `dispatch_child` or `paint_child` is found by its slot in `children()` instead. Focus stops are
  not widget ids, and that check doesn't compare them. `App` publishes no node of an ambiguous
  build. The locked snapshot holds only the synthetic window root, with the window title, no
  children and no actions. Focus clears. `A11ySnapshot::locked` is set, so a platform layer keeps
  secure input on while the lock lasts. `App::focus_changes` counts the lock and the unlock, so a
  platform stops a key press at either. A change of that flag alone still publishes a new revision.
  `A11ySnapshot::to_json` writes `locked` only for a locked snapshot. Every clipboard write drops
  while the snapshot before or after an event or update is locked. A pending text or composition
  event leaves the queue. No key, text, IME, paste, pointer, scroll or menu event reaches a widget,
  and a lock ends a live pointer capture. `App::deliver_to`, `App::deliver_to_opener` and
  `App::perform_a11y` refuse. Only the cancel of a discarded composition still reaches its owner, as
  **Composition cancel** describes. `App` still handles window events itself, such as resize, scale
  and window focus, and `App::update_root` still runs. The first build that is not ambiguous
  publishes normally and ends the lock. `App::is_locked` tells whether the window is locked. Two
  widgets whose ids are on one key lock it, so the bug shows at once. A widget whose id names a node
  another widget published does not, because no widget id decides who owns a node. A build is
  ambiguous too when it places a widget outside `children()`, or one child twice. So is a build in
  which a widget that published a modal node leaves a child to the toolkit. So is a build in which a
  focus stop names a node that neither its widget nor a widget below it published. A duplicate that
  lasts keeps the window locked.
- **Seal.** `access_reach.rs` plans the seal once per build. The seal reaches the nodes below a
  secure field, the nodes it owns, and the nodes below and owned by those in turn. An owned id
  missing from the tree ends no walk. A walk never enters an ancestor of its start. It never
  follows an `owns` entry that names the owner's own ancestor, as `prune_relations` drops that
  entry. Every walk shares one visited set, so the plan walks each node once. A walk that runs back
  into its own start or above it marks an ownership cycle. The plan then walks from each start
  alone, which keeps the result exact at a higher cost. A build without a secure field builds no
  index for the seal.
- **Schema.** `A11yNode` exposes all 34 `Role` variants, the 18-bit `States` set, 13 standard
  actions plus `CustomAction`, all nine `Relations` links, `A11yValue` (using exact `i64` units
  for Bitcoin amounts and `"Unknown"` for unknown numbers), `TextInfo` with Unicode scalar offsets
  and `range_bounds`, `TableInfo`, `SetInfo` and `LiveRegion`.
- **Snapshots.** `App::a11y_snapshot` returns the latest immutable `A11ySnapshot` with a
  monotonic `revision` that advances on any semantic change and stays unchanged on no-op events.
  `App::set_title` names the synthetic window root. When the root widget publishes its own
  `Window` node, that node's name stands. `A11ySnapshot::to_json` writes canonical indented JSON,
  and `A11ySnapshot::dump` prints a concise indented tree.
- **Events.** Pending events accumulate across snapshot revisions until `App::take_a11y_events`
  drains them. Every focus change emits `StateChanged` on the node that lost focus and
  `FocusChanged` on the node that gained it, or on the window when focus clears. Reparenting a
  surviving node emits `Reordered` on both containers. A table whose logical row or column count
  changes also emits `Reordered`, so a bridge can post its row-count notification. `App` derives
  `CompositionCommitted` only while it handles `Event::ImeCommit` or `Event::ImeUnmark`, because a
  cleared marked range alone can't tell an accepted mark from a cancel that restores the replaced
  text. Only the core emits
  `Created`, `Destroyed`, `FocusChanged` and `ActiveDescendantChanged`, so `App` drops those
  events when a widget emits them. A change to a description, the actions, the relations or the
  geometry advances the revision without an event, and a bridge reads those from the snapshot.
- **Validation.** `A11ySnapshot::validate` checks links, cycles, relations, custom action names,
  disabled and inaccessible action stripping, focus consistency, table coordinates and range
  bounds. The snapshot's `active_descendant` must equal the focused node's relation whenever that
  relation is eligible. Before it publishes, `App` drops relation targets missing from the tree, a
  node's own ancestors in `owns` and an active descendant outside its container.
- **Bridges.** After each frame a bridge reads `App::a11y_snapshot`, posts one notification per
  pending event and calls `App::take_a11y_events`. It calls `App::release_destroyed_a11y` for
  each `Destroyed` id, even one whose element it never created. It does both every frame, even
  with no screen reader running, because pending events and retired ids pile up between drains.
  A pending event can name a node that a later revision removed, such as `Created` and
  `Destroyed` for the same node within one frame. The bridge skips such an event, except
  `Destroyed`. `EventCx::announce` queues an `AppEffect::Announce`, which the platform speaks,
  and an `A11yEvent::Announcement`, which records the speech. The bridge posts no notification
  for the event, so each announcement is spoken once. Opening or closing a modal changes the
  inaccessible state of every background node, and the bridge may post one layout change for
  that whole batch of `StateChanged` events.
- **Limits.** `NodeIdMap` keeps at most the 4096 newest released records of keys rooted in
  `A11yKey::model` and drops older ones. Scrolling through large models bounds memory, and retired
  ids are never reused. A model key that returns after its record was dropped gets a fresh id. A
  widget that caches a dropped id of such a key no longer matches the key's node. A record of a key
  rooted in `A11yKey::widget` stays until the key takes that id back. The record of an id that
  retired without a key counts among the model records. Widget keys come from a fixed
  set of names in code. A key built from data, such as one per record, uses `A11yKey::model`. A key
  takes back a released id before it gets a fresh one. A key therefore keeps no more records than
  the ids it held at once. A widget without a published node gets the window origin for keyboard events.
- **Secure fields.** `App` publishes a `SecureTextField` node as a leaf without `value` or `text`.
  It drops the nodes below the field, the nodes the field owns, and the nodes below or owned by
  those. A build that gives a secure field's id to a second node locks the window, as **Lock**
  describes. It also clears the field's `owns` and `active_descendant`, while keeping links such as
  `labelled_by`. A secure node's `name` and `description` are the widget's labels. The toolkit can't
  tell a label from a secret, so the widget contract forbids putting field contents into `name`,
  `description`, announcements or any other node. A pending text or composition event stays only
  while its node is a plain text node in the published tree. Text typed into a shown password leaves
  the queue when the field turns secure or leaves the tree. Edits from `Event::Paste` and
  `Event::ImeReplace` queue the same text events, so turning a field secure scrubs pasted and
  replaced text too. `App` derives no offset events for a secure field, so the widget emits its own
  `CaretChanged` and selection events, and `ofw-ui` passes them on. A platform bridge must not post
  caret or selection-offset notices for a secure field, because a caret or selection position gives
  away the password's length, as
  [../design/wallet-accessibility.md](../design/wallet-accessibility.md) requires. `ofw-mac` drops
  them in `is_secure_suppressed`. A read-only secure field still takes caret and selection moves
  from an assistive tool.
  `A11ySnapshot::validate` checks only that a secure field has no `value`, `text`, children, `owns`
  or `active_descendant`. `App` also drops every `AppEffect::Clipboard` produced during an event or
  update when a `SecureTextField` held focus at the start or the end. It drops the write too when a
  widget on the emitter chain was secure before the event or is secure after it. Every dispatch path
  tags an effect with the raw ids of the widgets from the root to the emitter. A widget is secure in
  a publish when it published a secure or sealed node or was placed under a secure or sealed node. A
  widget in the tree also counts as secure with a stop on a secure or sealed node, or an incomplete
  build. Each publish records every secure widget's raw id and live id, so even an id retired in
  that update stays blocked. A locked publish counts every widget as secure. A write a widget queues
  on itself, through `take_effects`, drops when the build just published never completed that
  widget. A plain widget that leaves the tree during an event, such as a copy-and-close button,
  still writes to the clipboard.
- **Placement.** The toolkit builds the nodes of every widget in the tree once, through that
  widget's own scope. A widget publishes only its own nodes, so the builder knows the publisher of
  every node. A container places a child with `A11yBuilder::build_child`, which builds the child's
  nodes under the node open there. After a widget's `build_a11y` returns, the toolkit places each
  child in `children()` that the widget didn't place, in order. It builds them under the widget's
  first node, or under the node open around the widget when the widget published none. Such a child
  gets the widget's own origin and clip. A widget hides a child by leaving it out of `children()`. A
  container that calls a child's `build_a11y` itself builds that child twice, and the duplicate ids
  lock the window. That lock catches a child listed in `children()` that keeps its ids between
  builds. It misses a child the container leaves out of `children()`, which the toolkit never builds
  again, and a child that takes fresh ids each build. The nodes of such a call count as the
  container's own. Input for them goes to the container and never to the child, and the container is
  secure when they are, so the miss fails safe. Placing a widget that isn't in `children()`, or
  placing one child twice, locks it too. So does a widget that publishes a modal node and leaves a
  child to the toolkit. `build_child` uses the reference it gets only to pick a slot of
  `children()`, by address, concrete `TypeId` and raw id. Zero-sized siblings share an address, and
  a wrapper shares an address with its first field. The toolkit builds the widget that `children()`
  lists in that slot, never the reference. Passing a wrapper's first field in the wrapper's place
  matches no slot and locks the window. Any reference that matches no unplaced slot locks the
  window.
- **Records.** Each build keeps a record of each widget it placed, in `access_record.rs`. A record
  holds the widget's raw id, its parent's record, its children's records in the order of
  `children()`, and the live ids of the nodes the widget published itself. The first of those the
  seal left is its first published node. The record also holds the widget's anchor, the node open
  where the widget was placed, and its focus stops as live ids of the build. Each record also tracks
  whether the widget and all its unplaced children completed their build without unwinding. `App`
  keeps the records beside the secure set, with the snapshot. A locked snapshot keeps its build's
  records too. `access_record_match.rs` rolls back the records an unwound build added, clears the
  ownership of collided nodes and matches widgets across builds by slot path and live widget id.
- **Secure publishers.** `A11yBuilder` tracks the widget it builds now. It records that widget as
  the publisher of each node it adds. Only the builder sets a node's id, parent and children.
  `finish` puts back the id and parent `add_leaf` assigned and rebuilds each node's children, so no
  widget can change the tree's shape. `node_mut` reaches only the nodes that the widget built now
  published. It returns `None` for another widget's node. That check compares records, so a widget
  that answers another widget's id still misses that widget's nodes. `finish` also gives each node
  added as a `SecureTextField` that role back, and no `node_mut` call turns a field plain. A
  plain node can still turn secure, which only hides more. Each `node_mut` call records the node's
  `owns` before it hands the node out. `finish` gives each node every `owns` entry it had during the
  build, so no `node_mut` call unseals an owned echo. When a child's build returns or unwinds, the
  builder puts back the current widget, origin, parent and clip from before the child. When a child
  unwinds before finishing, the builder rolls back every node, publication and record inside that
  subtree while keeping `ambiguous` sticky. A container that catches a child's panic around
  `build_child` therefore still publishes its own later nodes, and its later siblings keep their
  own place. A container may catch a child's panic only there.
  `with_origin`, `with_clip` and `with_node` put back their state only when their closure returns.
  A panic caught around one of them leaves that state behind. A panic caught inside their closure,
  around `build_child`, leaves nothing behind. For each secure or sealed node, a publish records
  each publisher's raw id and that id's live id. It also records the id the node was given and its
  live id. A widget rebuilt on a secure node's id, or on the key's live id, therefore stays secure.
  A widget whose focus stop is a secure or sealed node is secure too, with its raw id and live id,
  even when a child published that node. Keys for a stop go to the widget that declares it, so
  that widget holds what the user types there. A widget placed under a secure or sealed node is
  secure too. This rule only adds ids. No id a widget picks, and no focus stop it names, hides the
  widget that built a secure field.
- **Actions.** Every focusable node exposes the `focus` action, so an assistive tool can focus
  each node the keyboard reaches. `App::perform_a11y` rejects actions on disabled or inaccessible
  nodes and on nodes outside an open modal, blocks
  unsupported actions, rejects text writes on read-only nodes while keeping caret and selection
  navigation available on text fields, and routes valid actions into the `Widget::perform_a11y` of
  the widget that published the node, and of no other. Whatever the widget answers, `App` drains its
  queues and publishes the state it changed. A rejected value can therefore still mark a field
  invalid and announce the reason. Static text (`Role::Text`) that lists no text action publishes
  its `TextInfo` to be read by character and by word only. `App` answers a caret or selection move
  on it as unsupported, as the macOS bridge refuses a selection set on read-only text. A platform
  bridge discovers `A11yAction::ScrollToRow` on any `Role::Table` node whose `actions.scroll_to`
  flag is true, with the logical row count in `table_info.rows`. `ScrollToRow` stays index-based
  because accessibility protocols address rows by index, and the table checks bounds when the action
  arrives.

## Rendering

`fonts.rs` holds `Fonts` (parsing the bundled Regular and SemiBold faces from `ofw-font`), and
`render.rs` with `render_path.rs`, `render_scope.rs` and `render_glyph.rs` implements `PaintCx`.
`PaintCx::fill_path` transforms finite `ofw_raster::Path` geometry in `f64` from logical points
into device pixels before filling. `PaintCx::draw_glyph`
rasterizes one glyph outline directly onto the canvas without line layout, heap string copies or
`GlyphCache` entries. Revealed glyph pixels still live in the desktop `Canvas` until the next
`App::render` clears it. `action_scope.rs` lends live `App` state to widget callbacks during
`App::perform_a11y`. `app.rs`, `app_capture.rs`,
`app_publish.rs`, `app_state.rs`, `app_wipe.rs`, `app_a11y.rs`,
`app_a11y_gate.rs`, `app_queues.rs`, `app_reach.rs`, `app_route.rs`, `app_seal.rs`, `app_secure.rs`,
`app_dispatch.rs`, `app_keyboard.rs`, `app_menu.rs` and `viewport.rs` implement `App`. `app_menu.rs`
sends a context menu's commands to the widget that opened the menu. `app_seal.rs` applies the seal
plan, and `app_a11y_gate.rs` decides which actions and deliveries a snapshot allows. `app_reach.rs`
decides which widgets input may reach in each publish. `app_dispatch.rs` routes pointer events, and
`app_keyboard.rs` routes keyboard events and targeted deliveries. Both walk the tree along the
build's records through `app_route.rs`. Each step takes the child in the slot of `children_mut`
where the build placed it, and checks its raw id there, so a sibling that answers the same id never
stands in for it. `App` is the retained-mode core that owns the root widget, viewport size, display
scale, focus state, `GlyphCache`, `Canvas` and published `A11ySnapshot`.

- `App::resize` clamps oversized logical bounds to the rasterizer's pixel limits, updates logical
  bounds and reallocates the pixel buffer at `size * scale`, then re-lays out the widget tree and
  refreshes the accessibility snapshot.
- `App::render` clears the canvas, paints the widget tree and draws the active focus indicator on
  top of the frame.
- `App::set_root` and `App::update_root` lay out and publish the rebuilt tree, and return the
  effects its widgets queued. `App::handle`, `App::perform_a11y` and `App::set_focus` return effects
  the same way, and `App::handle_event` also reports whether a widget handled the event.
  `App::deliver_to` sends an event directly to the widget that owns one node: the widget that
  declares the node as a focus stop, or else the widget that published it. The node must stay
  present, enabled, accessible and inside any open modal.
- **Composition cancel.** `App::cancel_composition` ends a composition the input method discarded.
  It sends an empty `Event::ImePreedit` to the widget that owns the composing node in the published
  build. When a wrapper declares a field's focus stop, the field paints focus,
  accepts forwarded edits and receives the cancel directly. The node's id
  resolves to its live id first, so a field that returned on a new id, or
  rebuilt under the lock, still gets the cancel. Duplicate node ids clear ownership under the lock,
  so a colliding sibling never takes the cancel. `App` then locates the pre-lock owner by slot
  path, concrete type and widget id. The cancel passes a modal, a disabled node and the
  lock, so no field keeps stale marked text. It carries no text, so it hands no widget anything to
  keep. Its effects pass the clipboard guard like those of any event, so a write during a lock still
  drops.
- `App::republish` refreshes layout and the snapshot after a caught panic. If the panic
  interrupted a queued Tab before the focus decision, recovery finishes that traversal once.
  This lets the host reconcile secure input with the recovered focus. The app also takes the
  default cursor as current, because the panic may have dropped a cursor change. It marks the
  host's cursor stale, apart from any reset raised during an event. The next effects always carry a
  `SetCursor`, even when the cursor did not change. It names the cursor a widget chose during that
  event, or else `Cursor::Default`. A widget that chooses `Cursor::Default` itself still sends it.

## Widgets

`widgets/label.rs`, `widgets/button.rs`, `widgets/text_field.rs` and `widgets/secure_field.rs`
implement the basic controls alongside `widgets/table.rs`.

- **Label.** `Label` paints one line of `display_safe` text ellipsized to its laid-out width. It
  publishes `Role::Text` with the escaped string in `A11yValue::Text`, up to 65,536
  scalars. Setting `decorative(true)` omits the accessibility node.
- **Labels and errors.** `is_label_content` combines the font's visible-base test with the
  toolkit's Unicode mark ranges. `Label::whole` suppresses a line that would be clipped.
  The paged reader spells out marks when a joined run exceeds the available width.
  `Label::set_hint_error` switches the hint between muted and error colours.
  `TextField::has_preedit` lets the form check for unfinished composition.
  `TextField::set_described_by` links the current message to the field. An edit to an
  invalid field schedules layout so a replacement hint gets its full measured width.
- **Button.** `Button` paints normal, primary, pressed and disabled styles meeting WCAG 2.2 AA
  contrast rules, with a 32-point default height. Left click with pointer capture, focused `Enter`
  or `Space` and `A11yAction::Press` run the same `on_press(&Button, &mut EventCx)` callback with
  live `App` state. `Button::description` supplies an escaped accessible description.
  Replacing a button with another instance that keeps its focus id cancels a held press.
  Pressed chrome paints only while the button holds live pointer capture.
  `Button::event` gates on `EventCx::runs_for(self)`. Disabled buttons show a dashed navy border
  with full-opacity navy text and expose no actions.
- **TextField.** `TextField` stores raw valid UTF-8 in `widgets/text_field/buffer.rs` and maps
  every scalar 1:1 through `display_safe` for painting and accessibility. New fields default to 4,096
  characters and clamp explicit `max_chars` limits at 65,536 characters. Plain `Key::Char` and
  `Key::Space` presses return `Handled::No` so the platform delivers `Event::Text`. The field
  handles selection, word jumps, pointer drag, `Cmd+A/C/X`, visible-slice painting, combining-mark
  hit testing, `ImePreedit`, `ImePreeditRange`, `ImeCommit`, `ImeUnmark`, `ImeReplace` and text
  accessibility actions in composed coordinates. A painted accent shares the base
  character's rectangle in `TextInfo`.
  `ImeUnmark` validates and commits the provisional document while keeping its selection.
  `Tab` clears active preedit and unfocused fields hide preedit underlines. Every
  event or accessibility action that ends a composition counts as an edit, also when the committed
  text stays the same, so state tied to the composition clears. A replacement
  wipes both old buffers and calls `on_change` only if the final committed
  value differs from the previous committed value. Selected
  ranges paint glacier with a 1-point navy border and navy text.
- **Field validation.** `TextField::with_validator` installs an optional check that returns
  a short static error. `with_decoders` registers functions that each read the original
  candidate and return an optional UTF-8 copy in `ofw_secret::Secret`. The same check
  runs on the whole candidate and each applicable decoding. Keep it deterministic and
  bound the input before decoding. Installing a check also screens any prefilled text.
  `ColumnWidthDialog::with_validator` configures its inner field.

  Typing, paste, cut, deletion, IME edits, accessibility actions and `set_value` check
  the proposed value before changing the field. A replacement uses the same scalar range
  as the edit. If the field would truncate an insertion,
  it checks the insertion, the entire proposed edit and the value that fits.
  A refused limit change preserves the old value. The new cap still applies to later edits.
  A refusal keeps the committed text and selection. It wipes owned input and clears
  marked text without reporting a commit, invoking the change handler or writing to
  the clipboard. The field draws the message below the input, marks the node invalid
  and sets its accessible description. It queues an assertive announcement.
  `validation_error()` clears on the next accepted edit. An empty insertion or
  deletion at the end of the text leaves it alone. Form validation remains separate.
  Refusals that end composition count as edits for form hints. The app drains
  the field and form queues before measuring those hints. A prefill error
  published during layout cannot speak on a later input event.
  `tests/field_validation.rs` covers prefills, truncation, decoders, cut, direct accessibility
  edits and the announcement after a refused commit.
- **SecureTextField.** `SecureTextField` stores UTF-8 bytes in place inside a fixed-capacity
  `ofw_secret::Secret` without reallocating or copying into plain strings. Edits wipe vacated tail
  bytes immediately, and `clear` and `Drop` wipe every byte of the capacity. The type has no
  `Clone` or `Display`, and `Debug` prints `SecureTextField(..)` only. Paste stays refused and
  wiped by default unless `allow_paste(true)` enables paste. Copy, cut, undo, drag and IME events
  stay refused and wiped. Hidden mode draws masked circles without touching secret bytes. Revealed
  mode draws one uncached glyph outline at a time through `PaintCx::draw_glyph` without `draw_text`.
  Its accessibility node sets `Role::SecureTextField`, omits `value` and `text` and reports only the
  character count in `description`. The node exposes the `read_back` custom action for polite count
  announcements. Speech escapes the original field name within 80 scalars. Only the count
  comes from the secure buffer.

`widgets/table.rs` and its private submodules (`model.rs`, `width.rs`, `selection.rs`,
`selection_range.rs`, `selection_scan.rs`, `scroll.rs`, `horizontal.rs`, `paint.rs`, `paint_marks.rs`, `input.rs`,
`nav.rs`, `a11y.rs`, `a11y_rows.rs` and `a11y_actions.rs`) implement `Table` over `TableModel`.

- **Model and selection.** `TableModel` requires `Any`. A table owner can downcast
  the owned model to update rows in place. A keyboard context menu on an unselected
  active row selects it before invoking the menu callback.
  `TableModel::row_key` returns a unique durable `u64` key per row,
  `TableModel::row_for_key` maps a key back to its current row and `TableModel::revision` returns a
  version number that changes whenever the model's rows, their order, their keys or their cell text
  change. Each key names one record for the table's life, and reusing an earlier key for a new
  record transfers selection to the new record. Toggling a row deselects the row only when its key
  is selected on that row. Otherwise the toggle moves the key's selection to the row. `Table`
  caches its last reconciled revision together with live selected keys, row indices, up to 64
  selected accessibility proxy rows in row order and active and anchor references. When the
  revision changes, the next event, layout, publish or selection query reconciles once. It prunes
  removed keys before a later reinsertion can match them again. Reconciling checks each stored row
  first. With up to 64 selected keys, it then makes up to 66 `row_for_key` calls, which include the
  anchor and the active row. Above 64 selected keys, one model scan finds the selected keys, the
  anchor and the active row. When the active key disappears, the active row stays at the same
  clamped index so the focus mark shows the new row before any `Enter`. When the revision stays
  unchanged, `Table::selected` and `Table::selected_keys` run in O(selected) time with no model
  lookups, and publishing uses the cached proxy rows without calling `row_for_key`. Shift+arrow and
  Shift+click range extension adds or removes only the rows between the old and new range ends,
  costing O(rows changed) per event. After a Cmd+Shift-click that leaves only the range selected,
  the next Shift move keeps that cost. The first Shift move after a revision change rebuilds the
  range once. `Cmd+A` costs O(rows) once per user action, and a revision change with more than 64
  selected keys costs one model scan. Models hold finite in-memory collections bounded by the
  wallet's parser limits. A `usize::MAX`-row model is supported for scrolling and painting only.
- **Selection queries.** `Table::single_selected_key` returns a key only for a single
  selection. It and `selection_count` avoid copying the whole selection.
- **Dependent controls.** `Table::relayout_on_input(true)` requests layout after a handled
  key or pointer press. This lets a view update actions for the selected row. The default is off.
- **Warnings.** `TableModel::cell_warning` gives a cell amber text and an escaped
  accessibility description. A selected warning keeps a light background behind its text.
- **Confirmation cells.** `TableModel::confirmations` adds a clock at zero or a check
  for a confirmed payment. The model supplies the displayed words, count and waiting
  warning. The toolkit adds a spoken explanation for a positive count.
  `TableModel::confirmations_are_outputs` selects output wording for coins.
- **Abbreviated cells.** `TableModel::display_cell` can shorten an identifier for paint.
  The accessible value still comes from `cell`. Both paths escape untrusted text.
- **Integer cells.** `TableModel::cell_integer` optionally supplies a signed value such as satoshis.
  The sanitized cell text stays the readable value. An integer that exceeds the column width
  shows an ellipsis alone so a prefix cannot pass for the amount. The final aligned
  text must fit the active clip on all four sides, inside selection and focus borders.
  This rule applies to confirmation counts too.
- **Layout and painting.** A table fills its available height even at 8,192 points and above.
  A dialog sheet uses a separate `LayoutCx` for its scrollable content. Inside that context a
  table requests its header and one to twelve rows. Side rails and menu layers use the same
  context to choose their height. A tall window alone never requests dialog sizing.
  `Table` paints a sticky header row with a sort arrow and only the body
  rows inside the viewport clip. Header titles, cells and status text pass through `display_safe`
  and `ellipsize` inside device-pixel clips, with a 512-character paint cap. Scroll position stays
  exact as a row index plus an `f64` sub-row offset, so million-row tables avoid rounding rows
  under the header and `usize::MAX` rows still paint at `End`. Layout keeps the user's wheel
  scroll unless the sort changed (scrolling the active row into view), the row height or table
  size changed (keeping the top visible row at the top, or keeping the active row in view when
  the active row was visible before the change) or the model revision changed while the active row
  was visible. Keyboard moves, clicks and accessibility actions still scroll their target row into
  view. When the body is shorter than one row, scrolling aligns the row top with the body top
  without flipping on repeat calls. Focused headers and active rows draw an inset navy and white
  focus mark, even when unselected. When the body holds focus while the active row is off-screen,
  the focus mark paints around the whole body. Entering the body preserves the vertical
  wheel offset, even when that leaves the active row offscreen.
  When the active header falls outside the table, the mark moves to the corresponding
  left or right edge. The table never records a
  zero focus rectangle without painting a mark. Selected rows draw a glacier fill, a 2-point navy
  border and a navy check mark.
- **Horizontal scrolling.** `Table::scrollable_columns` opts into measured floors. Layout
  reserves space for the scaled minimum, the header and `TableModel::column_sample`.
  The specified column expands into spare space until manually resized. Resizing preserves
  the measured floors. A horizontal wheel gesture pans the viewport. Header entry and
  navigation reveal the active column without moving the body vertically.
  An oversized right-aligned column starts at its trailing edge.
  Shift+Left and Shift+Right pan half a viewport inside an oversized
  column while the header has focus. `Table::column` exposes the measured column and
  `set_header_width_request` connects an existing table to the numeric editor.
- **Sorting and resizing.** Clicking a sortable header toggles ascending and descending order.
  The following resize rules describe the default layout.
  Dragging or keyboard-resizing a column clamps its width between `MIN_COLUMN_WIDTH` (16 points)
  and `MAX_COLUMN_WIDTH` (4096 points), shrinking later columns last-first toward their minimum
  widths and, when those minimums exceed the table width, down to `MIN_COLUMN_WIDTH`. Layout
  shrinks excess column widths the same way. A resized column keeps its configured minimum only
  when that minimum and the later columns' minimums fit right of its left edge. Otherwise the
  column and the space kept for later columns use `MIN_COLUMN_WIDTH`. When that clamp would narrow
  a growing column or widen a shrinking one, the column keeps its width. A zero or non-finite
  request, such as a drag that has not moved sideways yet, also keeps every width. Every edge stays
  inside the table after any resize while the columns' `MIN_COLUMN_WIDTH` floors fit. When even the
  floors exceed the table width, the last columns clip at the right edge while keyboard navigation
  and `Option+Left` or `Option+Right` still reach and resize every column. Column offsets accumulate
  in `f64`, so extreme widths stay finite. A drag ends on release or whenever `App` drops the
  pointer capture, a table holding a capture without an active drag releases the capture on its next
  pointer event and hover moves set the desired header cursor on each move while `App` deduplicates
  and resets the cursor on leave.
- **Keyboard and scroll.** The header row is a `Tab` stop before the body, and `Table::with_id`
  derives the header row identifier from the table identifier so rebuilds with the same identifier
  keep header focus. `focus_stops` leaves out the body when the body height is zero and leaves out
  both stops when the table's size is empty. `Left` and `Right` move
  between headers, `Enter` and `Space` sort, and `Option+Left` and `Option+Right` resize by
  `KEYBOARD_RESIZE_STEP` (16 points). Sorting and unhandled keys keep the horizontal
  pan in an oversized header. `Menu` or `Shift+F10` on the focused header row invokes
  `Table::on_header_width_request`, and visible `ColumnHeader` nodes expose the `set_column_width`
  custom action when the caller registers a callback. Callers apply validated edits through
  `Table::set_column_width_points`. In the body, arrow
  keys, `PageUp`, saturating `PageDown`, `Home` and `End` move or extend the selection. `Enter`
  activates the active row, and `Menu` or `Shift+F10` opens the context menu. Wheel scroll returns
  `Handled::No` when the scroll offset stays unchanged, so an enclosing scroller receives the event.
  While a status message or empty-table message hides the body rows, body keys, body clicks,
  right-clicks, body scroll and row accessibility actions do nothing and return `Handled::No` or
  `Unsupported`, while header sorting and resizing stay active. `Table::handle_event` returns
  `Handled::No` when `EventCx::runs_for(self)` is false, so direct event calls leave selection and
  callbacks untouched.
- **Accessibility.** `Table::build_a11y` sanitizes the table name and publishes logical counts,
  table and header sort directions, `Cell` header links, `SetInfo`, `active_descendant` and durable
  row ids. A model with duplicate keys breaks the `row_key` contract. The table then publishes one
  row per key (active, then visible, then selected, then margin), so screen readers reach only that
  row. Every snapshot still validates. Each row target remembers its published index and its key. It
  uses that row while the key still matches, and otherwise falls back to `row_for_key`. Header,
  status and row keys are model keys built from the table id, and their kinds start with `ofw-ui:`.
  The released-record cap covers tables rebuilt with new ids. Data rows avoid cell-joined names.
  Visible rows and the active row carry escaped cell values capped at 64 KiB with
  no spare capacity. An ellipsis replaces overflow after the last whole token that fits.
  Off-screen selected proxy rows carry escaped values capped at 512 characters
  and unselected off-screen margin rows stay leaf proxies. Sanitized cell values cache by row index,
  row key, column and detail level for the current revision, so duplicate keys never share text and
  an unchanged publish skips re-sanitizing cells. `Table::status` or `"No rows"` for an empty model
  publishes a named status row. When the table's size is empty or its body height is zero, the table
  publishes only its root and header row. Data rows and the status row stay out of the snapshot. The
  root then offers no `ScrollTo`. Root `ScrollTo`, root `ScrollToRow` and every row action return
  `Unsupported`, even before the next publish. A table of zero size also shows no header, so its
  headers offer and run no `Press`, `Increment` or `Decrement`. `Table::perform_a11y` handles
  `ScrollTo` (scrolling the active row into view) and `ScrollToRow` (moving active and anchor to
  that row) on the table, `Press`, `Increment` and `Decrement` on headers, and `Select`, `Toggle`,
  `ScrollTo`, `Press` and `ShowMenu` on rows. Row `ScrollTo` moves active and anchor without
  changing selection, `Press` makes the row active before calling `on_activate` and `ShowMenu`
  selects an unselected row and makes the target row active, mirroring pointer right-click.

## Composite chrome widgets

`widgets/icons.rs`, `widgets/sats.rs` and `widgets/live_queue.rs` provide shared helpers for wallet
chrome widgets.

- **Icons.** `widgets/icons.rs` draws finite vector status and transport shapes through
  `PaintCx::fill_path`. The shapes cover checks, clocks, hollow circles, warning triangles, USB
  plugs, QR grids, Nostr bubbles, dots and chevrons.
- **Satoshi formatting.** `widgets/sats.rs` formats Bitcoin amounts with exact integer math.
  `format_btc_sats` formats any `u64` satoshi count without floats. `checked_sum_sats` and
  `sats_a11y_value` enforce the `MAX_BTC_SATS` (`2_100_000_000_000_000`) supply cap.
  `sats_a11y_value` keeps missing amounts unknown. Above the cap, the header and transaction
  boxes display and speak `Amount invalid`. The integer carries no number.
  `format_fee_rate_tenths` computes BIP-141 `sat/vB` tenths using `weight_wu.div_ceil(4)`.
- **Live speech queue.** `LiveQueue` holds up to `MAX_QUEUED_SPEECH` (16) wallet announcements and
  escapes warning details with `sanitize_live_arg`. A signer template names the signer by
  its slot and fixed state wording only. `WalletSpeech` carries no nickname, because a nickname can
  come from another wallet's card and read like state, so it stays in the tile's own name. Repeated
  waiting, connection and signed updates coalesce per signer slot. A signed update removes any
  pending waiting update for the same slot. Eviction drops waiting and connection updates first.
  Blocking warnings can also fold signed slots or move a threshold notice into its lossless summary
  slot. When more than 16 distinct blocking warnings arrive before drain, `LiveQueue` emits an
  assertive summary of omitted warnings. Folded signed updates deduplicate slots in a set before
  announcing the count.
- **Long labels.** `widgets::label::LabelPage` shows escaped text or the original code
  points in pages of up to 1,000 scalars. Escaped tokens stay whole across page breaks.
  Use `Label::preview` beside a full inspector to limit the spoken preview to 160
  scalars including the truncation notice.
- **Landmark focus.** The root's `Widget::root_focus_changed` hook can remember the last
  focused stop for a region. It observes published focus changes and must leave the tree intact.
- **Scrollable pages.** `widgets::dialog::ScrollPane` gives a page a minimum height scaled
  with text size. It reveals the focused child or active descendant and lets a nested
  table take wheel events first. Successful `ScrollTo` and `ScrollToRow` actions reveal
  the requested target through the enclosing pane without taking keyboard focus. An
  unrelated publish keeps that offset. Page Up and Page Down scroll the pane if the
  focused control leaves the keys unused. `overlapping_pages()` changes the keyboard
  step from a full viewport to half. `ScrollPane::intrinsic` measures the full height
  of fixed content. With `reveal_groups()` a focus move reveals the immediate parent
  group when it fits. It also reveals an invalid field's linked error when both fit.
  An outer pane measures those bounds after accounting for inner scrolling. The pane
  restricts pointer input to the viewport. Both the pane and dialog ignore subpixel rounding
  when deciding whether to reveal a moved focus target.
- **SideRail.** `widgets/side_rail.rs` implements a navy (`#102F3B`) `Role::Navigation` landmark
  with `RailItem` buttons and `active_descendant`. `SideRail::set_badge` updates or
  removes an entry's alert and spoken reason. `Tab` crosses the rail in one stop, and arrow
  keys move across enabled items. Focus entry and arrow keys reveal the active item.
  Layout shows the initial destination and keeps a visible item visible through reflow.
  When a wheel hides it, layout preserves the offset within the new range. The open destination keeps
  `CURRENT | SELECTED` as the keyboard highlight moves. `Enter`, `Space` or clicks
  invoke `on_select(&SideRail, usize, &mut EventCx)` for enabled items only. Disabled items never
  become current. Accessibility actions use the publisher's placement origin.
  A popup panel's inset does not shift its callbacks. In a dialog the 480-point limit
  applies to each popup panel's height. Its anchor can use the full layer height.
  A menu opened from an item uses the rail's coordinates on both a press and a click.
  `SideRail::with_badge` marks an item with an exclamation mark and adds the escaped reason
  to the button name. The label, separator and reason share one 160-scalar limit and
  one truncation notice.
  Paint leaves space between a shortened label and its badge. `SideRail::max_width`
  caps the scaled width for narrow windows.
  The rail keeps `FocusRingStyle::OnRail` rings inside its navy bounds.
  A fixed rail in a row with a flexible page can take at most half the remaining width.
  This keeps the page visible when larger labels widen the rail.
- **Whole amounts.** `widgets/whole.rs` holds the rule that the chrome draws an amount whole or
  not at all, because a split or cut amount reads as another value. `amount_lines` wraps amount
  text only at spaces. When one word is wider than a line, the note `Widen to show amount`
  replaces the amount. `draw_amount_lines` draws the lines only when `PaintCx::shows_whole` finds
  that the active clip and the canvas show all of them. The accessible value always keeps the
  exact amount.
- **Header.** `widgets/header.rs` implements a `Role::Header` bar with a sanitized `Role::Heading`
  wallet name and threshold text. It also shows an optional test-network badge, an exact balance
  and an optional action child. Narrow or scaled layouts wrap threshold, badge and balance text
  inside the header width. The balance follows the whole-amount rule. Accessibility
  children inherit the painted header clip, and an action control that the header does not
  show whole leaves the tree until it fits again. Test networks draw an amber warning
  triangle and border.
- **StatusBar.** `widgets/status_bar.rs` implements a polite `Role::StatusBar` live region on light
  surface tokens. `StatusBar::tab_stop` adds the landmark to the keyboard focus order.
  `StatusBar::set_notice` temporarily uses the backend slot for a fixed application
  message. Clearing it restores the backend summary.
  `StatusBar::on_details` also accepts Enter, Space, a click or an accessibility press.
  It reserves the caller's requested workspace height and shortens the backend name to
  show the connection state and the details action.
  It publishes representable counts as `A11yValue::Int` and falls back to
  `A11yValue::Text` above `i64::MAX`. The sync value and polite announcement both include the
  unit, as in `Block 812,400 of 870,000`. The first snapshot establishes the baseline. The app
  compares heights on the final publish and sends the latest change once to each channel.
  A covered status bar updates its baseline silently. Dismissing a modal never replays its
  progress. A publish without an effect drain keeps the latest visible change until the
  next drain. A focus change through `App::set_focus` also drains pending speech.
  Covering the bar or leaving sync drops pending progress.
  A slot names one signer. Only its first entry shows. Its presence group keeps its node when
  other slots move or disappear.
  Presence groups use distinct shapes and words and names capped at 160 scalars. Backend
  names fold spaces before the length cap. The bar paints the lines it measured. By default, long backend
  summaries wrap across lines for every backend state. A letter wider than the line
  keeps its accent. When the bar is too short for every line, the
  name is ellipsized so the whole state, such as `connected, block 890,000`, stays on the first line
  when it fits there, and its first word does otherwise. A state that fits the line only by itself
  leaves the name out of view, and the accessible value keeps it. One fit test decides every line,
  with no slack: a line fits when its laid-out width is at most the text room, the rule
  `ofw_font::wrap` breaks by. Paint draws those lines as they are, so a state that fits by any
  margin shows whole. Accessibility clips match painted bounds.
- **SignerTile.** `widgets/signer_tile.rs` implements a `Role::Group` signer card with a child
  `Role::CheckBox`. It places the assurance level beside device metadata when space allows and wraps
  it onto its own line when narrow or enlarged. It wraps status or recovery text and adds a
  `Show QR` `Button` only for `SignerTileState::ShowQr`. A child control that the tile does not show
  whole drops focus and actions, because a control cut by the tile's edge would take presses while
  partly out of sight. The check box accepts `A11yAction::Toggle` and `A11yAction::Press` and passes
  the entered caller into `on_toggle`. The check box alone holds the selection, so `info()` and
  `is_selected()` agree at once, also in a parent's layout before the tile lays out. The `Show QR`
  button uses just the signer slot in both paint and speech. The check box says
  `Select Signer N`. The group names the slot and escapes the nickname within 160 scalars,
  including the prefix. The metadata leaf escapes the manufacturer and device id separately
  so a long manufacturer cannot hide the id or assurance.
  The error description escapes the recovery text. Focus movement never toggles selection.
  `Signed` help text states that the signer screen remains authoritative.
  `standard_assurance_warning` deduplicates selected signer slots and warns when at least two
  distinct selected slots use `Assurance::Standard`.
  `SignerTransport` covers USB, QR, file exchange and Nostr.
  `SignerTile::choice` takes a stable checkbox id, the slot, name, status lines and
  selection handler. It leaves assurance claims to the caller.
  `SignerTile::overview` returns a `SignerOverview` card with the same frame and
  bounded group name. It takes a column of status lines and an action button. This
  form has no selection control. Use `with_id` to keep the group with its slot during
  a refresh.
- **TxDiagram.** `widgets/tx_diagram.rs` paints a three-column flow diagram with quadratic
  connectors. It switches to a vertical linear layout below `520 * text_scale` logical points or
  whenever exact monetary amounts or fee lines would truncate. Box amounts, the fee and the fee rate
  follow the whole-amount rule. Tall diagrams scroll vertically by wheel, keyboard and
  `A11yAction::ScrollTo`. Sections and individual input and output groups also expose
  scroll targets when an enclosing pane clips the diagram. The transaction card paints
  its warnings below the fee and metadata lines.
  Each warning key uses the diagram ID, the SHA-256 digest of the complete source and the occurrence number.
  A rebuild with the same diagram ID preserves warning identity across reorders.
  `set_model` reuses the keys when the warnings and their order stay the same.
  A warning cut to 160 scalars for speech also has
  read-only text for navigation up to 65,536 escaped scalars.
  Each escape token shares the cell of its painted character. Spaces that wrapping removes,
  hidden suffixes and the truncation notice have empty cells.
  Paint and warning cells share the card's inner width. The warning and pagers use
  the same window position and pixel rounding as the painted clip. The warning and
  each character also intersect the active viewport before rounding. A strip that covers
  no device pixels gets empty bounds. Scrolling keeps the full navigable text.
  Input boxes keep outpoints visible alongside separate wallet labels. Output boxes middle-ellipsize
  long addresses or raw scripts and mark inferred change as `Believed change`. `compute_fee`
  enforces order-independent precedence where invalid sums override missing inputs, then returns
  `TxFee::Unknown` when inputs are empty or missing. Both fee nodes give the painted reason
  for an invalid fee in the value itself. One page model in `tx_diagram/pages.rs` drives
  paint, the pointer pagers and `Linear details`. A list that fits shows on every page, and each
  entry of a list that pages shows on exactly one page. A side with more than
  `MAX_VISUAL_FLOW_NODES` (32) entries shows 31 a page and a pager box that names its run and the
  page, such as `Inputs 32–33 of 33` and `Page 2 of 3 · Next`. A side that runs out before the last
  page shows only its pager, such as `All 33 inputs on earlier pages`, and never repeats an entry.
  More than four warnings show four a page, with a pager line under them, centred in a row at least
  `MIN_TARGET_SIZE` high. The page count is the largest of the three lists. `Right`, `Enter` and
  `Space` turn the page forward and `Left` turns it back. A press on a pager turns it forward when
  the diagram's bounds show the press. A side with no entries shows one box, `No inputs` or `No
  outputs`, whose lines layout measures and paint draws from one source. Each pager box is measured
  from the label it paints, and the label wraps like any text, never by the whole-amount rule, and
  paints line by line, so a pager an edge cuts still shows the lines in view. A layout with no room
  keeps the page and scroll for when the room returns. `Linear details` holds the fee, then the
  warnings, inputs and outputs of the current page, each at its painted rect, and an `Additional
  entries` button at each pager, whose `A11yAction::Press` turns the same page. Each pager
  needs at least `MIN_TARGET_SIZE` (24 points) in both dimensions. Layout omits a side
  pager or warning pager when its row is too narrow. A side pager clips its label to
  the box. Keyboard paging still works when no pager fits.
  Each button uses its pager's purpose as a key. Inputs, outputs and warnings keep their
  own nodes while other pagers come and go. A page holds at most 70 detail entries, under `MAX_A11Y_DETAIL_NODES` (128). Each input
  and output entry is a `Group`, `Input N` or `Output N`, whose description holds only what its
  nodes leave out: an input's sequence, sighash type and wallet label, and an output's believed
  change and wallet label. The group holds an `Amount` text node with the exact amount, then the
  identifiers: an input's `Outpoint` and `Address or script`, and an output's `Address` and
  `Script`. Each identifier is a read-only `Text` node with `TextInfo`, so a screen reader moves
  through it by character and by word. It takes no caret or selection move. A blank one gets no
  node. Paint and speech skip leading spaces before any length cap. Line breaks and other
  visible replacements stay in place, as do spaces inside the identifier. `BoxRows` in
  `tx_diagram/paint_text.rs` places the lines for paint and nodes alike. The amount node takes
  the amount's rows. The painted identifier takes the primary line. When no source glyph fits,
  the node has an empty rectangle and no character rectangles. Continuations and identifiers
  without a painted line also have no hit area.
  `SideBox` keeps the fitted line and each glyph's source index. The fitter doubles its search
  size until overflow and bisects the remaining range. Both cuts keep zero-advance marks with
  their bases. In a read-only identifier a painted mark shares its base's rectangle, so a
  visible range includes a trailing accent. The suffix keeps its original offsets. Snapshot validation requires a nonempty
  `TextInfo.char_bounds` to cover every scalar in the published part. Characters hidden by an
  ellipsis have empty rectangles. Even an outpoint painted with a 160-character limit can need
  65,536 rectangles (1 MiB) if its first published part fills the text limit.
  An identifier of up to 65,536 characters is one node. A
  longer one splits into parts of up to 65,536 characters, such as `Script, part 1 of 2`.
  If a base and its marks exceed one whole part, the last node counts that sequence and
  the rest of the identifier as omitted. If even the first sequence cannot fit, one node
  reports the count with an empty value.
  A hex script splits between bytes. An identifier takes at most four parts, 131,072 bytes of script, more than
  the 100,000-byte data-carrier outputs Bitcoin Core 30 relays. Past that, its last part says how
  many bytes it leaves out for a script. The mixed input field counts characters because it
  has no encoding tag. An output script can say `Script, part 4 of 4, 3 more bytes not shown`.
  No standard transaction carries an output script over 100,000 bytes, as `MAX_STANDARD_TX_WEIGHT`
  is 400,000 weight units. The signing flow must refuse a larger script. An entry holds at most
  nine nodes. Detail nodes carry input sighash types and collision-free keys.
  `set_model` drops the layout cut for the old model. Paint and `Linear details` show no entries of
  a page cut for a list of another length, so a model replaced while the diagram has no room, as in
  a dialog with no space, waits for the next layout.
- **Dialog and ColumnWidthDialog.** `widgets/dialog.rs` hosts a background widget and an internal
  modal sheet child that publishes `States::MODAL` only while open. Every child inside the open
  sheet sits inside the modal node, so opening and closing never lock the window. Closing an already
  closed dialog is a no-op. Reopening a dialog in the turn that closed it drops the queued focus
  return. A fresh opening or `set_content` on an open sheet requests entry, even on reused ids.
  The top eligible dialog tries its heading first when configured, then its first control, then
  its fallback heading. A covered or locked sheet waits without forcing the upper dialog to
  scroll. A sheet with no available stop keeps its pending entry. An explicit request from
  `on_cancel` can override the return to the opener. The heading becomes a focus stop when
  the focus order holds no stop inside the open sheet. `widgets/dialog/heading.rs` asks the order
  itself after each build, once the seal, alias resolution and reach are done. So a wrapper that
  declares its secure field's stop, a stop the seal removes, and a field rebuilt on a retired id
  each leave the heading to take focus. Only a dialog whose heading is inside the open modal's
  scope offers it. A dialog that a popup menu or a second dialog covers offers none. Neither
  does a dialog with an open dialog in its own sheet. The inner sheet is then the open modal.
  Modal isolation made the covered heading inaccessible, and an
  inaccessible node exposes no action. The dialog offers its heading again once the covering modal
  closes. The entire card interior scrolls vertically and keeps focused controls visible across
  `Tab`, `Shift+Tab` and `A11yAction::Focus`. The focus target is the focused node, or the active
  descendant of a focused composite such as a menu or a rail, so keys that move an active row or
  item reveal it. A reflow that moves a target the viewport showed brings it back into view. A
  publish that a wheel scroll causes, the dialog's own or a child's such as a menu scrolling its
  rows, only notes where the target is and never moves the dialog. So a wheel scroll that left the
  target out of view stays, and later hover and wheel publishes do not snap it back. A focus move in
  the same publish still reveals the target. The reveal keeps a margin of up to 6 points around the
  target, shrunk to the room the viewport has, so a target that fits is never clipped. The sheet
  clips off-screen focus rings and pauses wheel, paging and focus scrolling during live pointer
  captures. Release reveals a pending focus move once. A wheel, focus clear or lock cancels
  that reveal. Tab, accessibility focus, resize and theme changes can bring the same control
  back into view without a focus event. Unhandled text-producing keys return `Handled::No`
  so macOS delivers paired text events into dialog fields. Unhandled text and paste
  events also return `Handled::No` so `App` wipes
  secret buffers while modal reach blocks background widgets. `ColumnWidthDialog` validates ASCII
  integers across its configured range (default `16` to `4096` points) and syncs live field and
  preedit text. It clears invalid state on edit and when a composition ends by any path, links
  errors through `described_by`, wraps narrow layouts and passes the entered caller into callbacks.
- **Menu and MenuLayer.** `widgets/menu.rs` implements a keyboard and pointer `Role::Menu` with
  check items, radio items, separators and submenus. Focus entry reveals each active row
  along the open path. Reflow keeps a visible row in view and preserves a wheel offset that
  hid it, clamped to the new range. The menu supports shortcut labels and matching.
  Call `MenuSpec::with_submenu_id` on each nested specification to give the opener a persistent ID.
  Give sibling openers distinct IDs. The key stays with the opener across edits and reorders,
  even when two openers have identical titles and command trees.
  A panel and its children refer to the opener by ID to keep the keys small.
  The row fits the title first. It shows a shortcut only when the entire hint fits beside
  the title. The binding and its accessible description stay available in a narrow panel.
  Paint and speech escape the key before adding modifiers. A combining mark cannot attach to the separator.
  A key the sanitizer leaves intact but the shortcut font cannot show alone gets a code
  point label such as `U+3099` in both paths. Key matching still uses the original character.
  The menu treats `Key::Char(' ')` and `Key::Space` as the same key in hints and input.
  `Escape` and the unmodified arrow, `Home`, `End`, `Enter` and `Space` keys stay with the menu,
  so an entry bound to one of them neither runs on it nor advertises it. `Tab` and `Shift+Tab` stay
  with focus traversal in a standalone menu and a popup alike, so an entry shortcut never traps
  them. The menu supports per-panel scrolling, depth bounds, durable entry keys and high-contrast
  active and disabled borders. `MenuLayer` marks its open `Menu` with `States::MODAL` so popup menus
  own input above both normal screens and open dialogs. Hovering a parent opener preserves its open
  submenu, and panel padding consumes hits without falling through. An expanded opener's clip takes
  in every submenu panel below it, so a bridge hit test reaches the items of nested submenus at any
  depth. `Escape` collapses submenus before closing `MenuLayer` or an enclosing dialog. `Tab` closes
  `MenuLayer` and restores the opening focus stop while `MenuCommandOut.opener` keeps the opening
  widget id for `App::deliver_to_opener`. Callbacks receive the entered `&Menu`, and an explicit
  focus request inside `on_command` overrides restoration on pointer, keyboard and accessibility
  activation. A closed menu stays among the layer's children and publishes no node, so the clipboard
  writes, announcements and focus request of its last command drain in the same turn as the close.
  The layer owns the popup's opener and anchor and reapplies them to the hosted menu, so a menu that
  replaces an open popup through `menu_mut` takes focus and routes commands to the same opener.
  Reopening in the turn that closed the popup drops the queued focus return. A reopening for the
  opener the popup is open for, or just closed for, keeps the stop it holds, learned or named,
  unless `open_at_with_focus` names another. A named stop stays named, `None` included, so the
  reopening learns no other stop from the focus, also in the update that named it. One check tells
  whether two openings name one opener: their ids are equal, resolve to one live id, or belong to
  one key. So a keyed widget's held and live ids count as one, also while its key has no live id, as
  when the opener leaves the tree and returns in the update that refreshes the popup. A reopening
  holds the old stop until the check can resolve ids. The layer replays all opens and closes
  in order. A different opener or a plain opening without an opener breaks the chain, even
  when the original opener comes back in the same update. The layer processes menu dismissals
  before learning the focused stop from the previous publish. It settles before widget drains
  and on both sides of layout, including the first layout. Only the active popup takes initial
  focus, after explicit requests and returns. A covered or locked popup waits. On close, the
  layer passes the last published return to `App` separately from widget focus requests.
  Refreshing a popup for B and closing before the next unlocked publish still returns to A
  if the popup was last published for A. Closing first and reopening starts a fresh opening.
  The raw stop preview from `close()` can differ from the return the window accepts. An
  implicit stop must belong to the opener as its owner or publisher. A named stop needs only
  a valid live destination in the permitted scope. It can be behind several closing overlays.
  Replacing the hosted menu or naming the same stop through an alias keeps the
  [return binding](#focus).
  A plain opening with no opener requests no return. A named `None` requests a clear on a plain
  screen.

## Tests

- `tests/spoken.rs` checks speech substitutions, literal brackets and truncation.
  `tests/text_size.rs` checks reading steps, invalid scales and theme changes before layout.
- `access_id_menu_tests.rs` checks key sizes for long submenu titles and many commands.
  `tests/menu_identity.rs` reorders identical command trees and activates a saved opener.
  `tests/menu_reserved_keys.rs` checks both forms of Space with and without modifiers.
  `tests/chrome_callbacks.rs` compares popup placement across input paths.
- `widgets/menu/paint_entry.rs` checks the labels used to paint and measure shortcut keys.
- `tests/widget_escape.rs` compares paint and speech for labels and modified shortcuts.
  `access_escape_tests.rs` checks accents in labels, signer titles, table cells and live speech.
  `tests/text_field_a11y.rs` checks the visible range and caret at a trailing accent.
- `tests/access_more/serialization.rs` checks optional metadata and string escaping in canonical JSON.
  `tests/sync_republish.rs` checks recovered sync speech on focus changes and newer updates.
- `widgets/tx_diagram/side_box.rs` bounds the number of width checks for a long script.
  `widgets/tx_diagram/a11y_identifiers.rs` checks empty cells at a zero paint limit.
  `widgets/tx_diagram/a11y_details.rs` checks that unchanged warnings skip hashing.
  `tests/tx_support/warning_edges.rs` checks warning cells and ink at narrow card widths.
  `tests/tx_support/identifier_edges.rs` checks blanks, hidden breaks, accents and part boundaries.
  `tests/tx_diagram_paging_regressions.rs` checks warning IDs after a rebuild and character
  rectangles on wrapped lines.
- `theme.rs` verifies every documented relative luminance and all ten WCAG contrast ratios.
- `tests/focus.rs`, `tests/focus_more.rs`, `tests/focus_changes.rs`, `tests/focus_stop_owner.rs`
  and `tests/keyboard_eligibility.rs` cover keyboard focus. They cover `Tab` and `Shift+Tab`
  cycling, focus stops a widget publishes without a group or under a disabled or inaccessible one,
  and the focus change count. They also cover `Enter` and `Space` press activation and
  innermost-first `Escape` handling across modals and overlays. Further cases cover keyboard and
  accessibility menu origin translation and toolkit disabled, inaccessible and sealed gating on
  keyboard-routed events. The rest cover composite `active_descendant`, modal focus restoration
  and pixel-exact focus rings including window edges.
- `src/app_focus_tests.rs` and `tests/focus_rules_entry.rs` check priority, authorization,
  locks, traversal and replacement of a review or secure prompt. `tests/focus_rules_popup.rs`
  checks submenu cancellation, opener changes, nested closes, header reflow and replacement
  of a menu or review. `tests/focus_rules_restore.rs` covers lost controls, hidden closes,
  interrupted entry, fallback headings, custom modals and background refreshes.
  `tests/focus_rules_scroll.rs` and `tests/dialog_behind_modal.rs` cover wheel positions,
  covered sheets, composite entry, nested panes, live capture and changes during a rebuild.
  The focus suites share fixtures in `tests/focus_support/` for these cases.
- `tests/focus_change_stops.rs` checks the focus change count as `Tab` moves between a table's
  header and body stops. It also checks a focused body stop that leaves the focus order.
- `tests/window_focus.rs` checks that `Event::FocusWindow` reaches the focused widget, so it learns
  when the window loses focus and when it gets focus back.
- `tests/unreached_widgets.rs` checks that a queued clipboard write or context menu from a widget a
  caught build panic left unbuilt drops, and that the same widget's write and menu pass once the
  build reaches it. An unbuilt widget on a built sibling's id locks the window, and its write and
  its menu drop.
- `tests/unbuilt_secure.rs` checks that an unbuilt widget below a caught build panic locks the
  window when its focus stop names a published secure field. It checks that a widget turning secure
  before a caught sibling panic drops event-time clipboard writes and context menus. A widget that
  panics before `add_leaf` drops queued clipboard writes and takes no keys. A plain copy-and-close
  button that removes itself on click still writes to the clipboard.
- `tests/panic_rollback.rs` checks that a caught `build_child` panic rolls back half-built secret
  nodes, unsealed echoes and background panes behind crashed modals. The rollback also scrubs
  pending secret text events. An event-time context menu still passes when a keyed widget refreshes
  an aliased widget id during that event.
- `tests/paint_clip_unwind.rs` checks that caught root and child paint panics unwind leaked canvas
  clips while keeping ancestor clips intact. Extra `pop_clip` calls inside a child cannot pop an
  ancestor's clip.
- `tests/caller_effects.rs` checks that direct `Widget::event` calls fail closed without
  `EventCx::dispatch_child`. A direct call to a secure child drops clipboard writes, announcements
  and accessibility events. A direct call behind a modal drops menus, focus requests, pointer
  captures, cursors, focus checks and grandchild dispatches. Direct calls to an offset-zero inner
  widget sharing its wrapper's id also drop effects. Direct calls to `Table` leave selection and
  callbacks untouched.
- `tests/distinct_ids.rs` checks that a wrapper and its first field on one id lock the window. The
  wrapper hears no key while that lock holds. The cancel of a composition under that lock reaches
  the field rather than the wrapper. Placing a closed wrapper's hidden field locks the window
  without building the field. Dispatching or painting a closed wrapper's hidden offset-zero field
  drops every event, effect and focus check. A caught panic in `dispatch_child` or `paint_child`
  restores the context's entered stack and origin.
- `tests/linear_actions.rs` checks that a `Row` or `Column` with a node of its own never hands an
  action on that node to a child.
- `tests/layout.rs` and `tests/layout_more.rs` cover `Row` and `Column` flex weights, padding,
  gaps, cross-axis alignment, pixel-snapped 2x boundaries and borders, resizing at 1x, 2x and 1.5x
  scales, viewport clamping, pointer coordinate translation, capture release, clipping, rounded
  fills, text painting and hostile or extreme finite dimensions.
- `tests/access.rs`, `tests/access_more.rs`, `tests/access_events.rs`, `tests/access_lifecycle.rs`,
  `tests/rebuilt_focus.rs` and `tests/access_validate.rs` cover revision increments, pending event
  accumulation, all semantic diff events, `perform_a11y` dispatch, read-only text selection, IME
  composition and cancellation, persistent `NodeId` identity across disappearance and delayed
  retirement, focus survival across tree rebuilds, structural invariant and cycle rejection, Unicode
  scalar `range_bounds`, sanitized live arguments and the golden JSON snapshot in
  `tests/trees/basic.json`.
- `tests/access_contract.rs` holds the bridge contract. Every pending event names a live node,
  except `Destroyed`, and every published tree validates, through aliasing, nested modals, table
  growth, clips and widget-claimed events. `tests/access_actions.rs` and `tests/access_secure.rs`
  cover rejected actions and secure fields. `tests/access_secure/relations.rs` checks sealing
  children and owned nodes of secure fields.
- `tests/menu_openers.rs` checks that a context menu command reaches the widget that opened the
  menu, also when its id differs from its node's id, and never a widget that publishes a node
  under the opener's id. A menu a widget queues names that widget, whatever opener it supplied. A
  disabled opener and an opener behind a modal refuse the command with no effects.
- `tests/placement_identity.rs` checks that zero-sized siblings each build once, and that placing
  the first field of a listed wrapper locks the window.
- `tests/first_node.rs` checks that a widget whose first node the seal removed takes keys at the
  origin of its first published node.
- `tests/forwarded_keys.rs` checks that a container that forwards a key through `dispatch_child`
  never hands it to a sealed child, or to a child across an open modal. That child still takes a
  click.
- `tests/hidden_twins.rs` checks that a container that forwards events through `dispatch_child`
  to a hidden twin of a listed child hands the twin nothing. The twin hears no click inside a
  modal, writes nothing to the clipboard, and hears no key typed into a secure field.
- `tests/modal_hosts.rs` checks that a modal host that leaves a child to the toolkit locks the
  window, and that a dialog that places its content inside its modal node takes input. A widget
  that hides one of its nodes inside the modal still takes keys, and a hidden leaf there takes
  clicks.
- `tests/modal_input.rs`, `tests/modal_attribution.rs`, `tests/modal_regions.rs`,
  `tests/focus_ring.rs`, `tests/layout_snap.rs` and `tests/app_sync.rs` cover modal input isolation,
  focus rings and flex edges at 1.5x, and the effects and layout of rebuilt trees. The widget right
  above a modal gets no key the modal declines, and no handler around a modal gets an unfocused
  `Escape` the modal declines. A background pane beside a modal gets no input, with or without a
  node. A widget with nodes both inside and outside a modal gets clicks but no keys. Two widgets
  whose ids resolve to one live id lock the window, also when the build gives their key that id.
  Widgets on two keys don't. Unit tests in `viewport.rs`, `access_id_tests.rs`,
  `access_id_keyless_tests.rs`, `access_reach_tests.rs`, `access_record_tests.rs` and
  `app_reach_tests.rs` cover viewport clamping, the key-centric id map, ids without a key, how often
  the seal indexes a build, the records a build keeps and the reach of each widget. Unit tests in
  `access_builder_place_tests.rs` check that child identity distinguishes an offset-zero wrapper
  from its first field. Unit tests in `access_escape_tests.rs` check every named control and two
  unsupported glyphs against their expected tokens, that a literal `[` never passes for a token,
  that a cut name never splits a token and that the cap holds whatever room the prefix leaves. Unit
  tests in `app_wipe_tests.rs` check that late text to a removed secure field is wiped until the
  bridge releases its node, and that an id no held node names leaves the retired set at the next
  publish. Unit tests in `widgets/table/a11y_rows_tests.rs` check that published cell strings stay
  within the 64 KiB byte budget in both length and capacity. A widget without nodes takes the region
  of its anchor, and one placed under a sealed node is secure. A container that answers its child's
  id still misses the child's nodes through `node_mut`.
- `tests/debug_redact.rs` checks that no debug form shows typed text.
- `tests/keyless_ids.rs` checks that every id a node without a key published still names the
  node after its second hide.
- `tests/ime_cancel.rs` checks that a composition cancel reaches its owner behind a modal and
  while locked, also after another publish under the lock and after the field returned on a new
  id. A write the owner makes during the lock drops. A twin or colliding sibling that publishes a
  duplicate node id never takes the cancel. A stray stop on the field or on an unpublished node
  takes no cancel.
- `tests/publisher_routing.rs` checks that keys, targeted events, actions, focus, the focus ring
  and the pointer capture for a node reach its publisher, and never a widget whose id names the
  node.
- `tests/focus_ring_owner.rs` checks that a column or a frame whose id names its child's focused
  node gets no ring, and that the child gets it. A widget in a column inside the test overlay's
  open dialog paints as focused, because each container paints its children through `paint_child`.
- `tests/stop_lock.rs` checks that keys for a stop go to the widget that declares it. A stop on an
  unrelated widget's node locks the window, and a stop on a node nobody published takes no focus.
- `tests/placement.rs` checks that the toolkit places each child once. A child the container
  leaves out publishes under the container's node, or under the open node when the container has
  none. A direct `build_a11y` call, a child placed twice and a widget placed from outside
  `children()` each lock the window.
- `tests/paste_and_menu.rs`, `tests/deliver_to.rs`, `tests/clipboard_security.rs`,
  `tests/clipboard_alias.rs`, `tests/clipboard_emitters.rs`, `tests/clipboard_publishers.rs`,
  `tests/clipboard_rebuilds.rs`, `tests/clipboard_reid.rs`, `tests/clipboard_stop_owner.rs`,
  `tests/clipboard_caught_panic.rs`, `tests/builder_structure.rs`, `tests/duplicate_ids.rs`,
  `tests/secure_duplicates.rs`, `tests/owns_restore.rs`, `tests/retired_ids.rs`, `tests/key_ids.rs`,
  `tests/keyed_widget.rs`, `tests/lock.rs`, `tests/lock_turn.rs`, `tests/secure_id_reuse.rs`,
  `tests/seal_lock.rs`, `tests/seal_walk.rs` and `tests/seal_cycles.rs` cover paste, menu and
  clipboard routing. They cover queued `Paste` and `ImeReplace` scrubbing when a field turns
  secure. They cover
  `MenuCommand` bubbling from the focused widget to its ancestors and targeted non-bubbling delivery
  through `App::deliver_to`. They also cover event-time `AppEffect::Clipboard` filtering on secure
  fields. The filter covers aliased secure fields, widgets below a secure field and secure focus
  stops. It covers secure fields published under a key, and plain widgets rebuilt on a secure
  field's id or on its key's live id. It covers a root swap that removes a secure field, and widgets
  whose id or stops name another widget's secure field. It covers a secure field whose id a widget
  changes through `node_mut`, a widget that tries to change another widget's node, and a node that
  reuses a secure field's id. `node_mut` misses a child's nodes, so no container turns its child's
  field plain, detaches its child's sealed node or relabels its child's field. No sibling turns the
  field plain either. A sibling that shares the owner's id locks the window. A node that reuses an
  id the build already assigned locks it too. The tests reach the lock through an owned echo, a
  modal popup, a table header, chained duplicates, the window root and a modal node. A locked window
  publishes no secret and passes no clipboard write. Every secret check reads each text a snapshot
  carries, in its nodes and its pending events, through `tests/secret_support`. The `Debug` form of
  a snapshot hides values and event text, so no check searches it. A text event a widget queues
  while the window is locked leaves the queue. No input reaches a widget while it lasts, and the
  next build without a duplicate ends it. A lock and an unlock each count as a focus change, and a
  lock ends a pointer capture without focus. A build that meets a duplicate again leaves the id map
  as it was. A widget that replaces the relations of its own node, or adds `owns` entries through
  `node_mut`, keeps the owned echo sealed. An `owns` entry a first `node_mut` call adds survives a
  second call that replaces the relations. An id from another map, or a key whose id retired once or
  twice, never splits a field from its echo or its stop's owner. A widget that caches its key's
  first id matches its node after each hide. A field that owns a missing id still seals what it
  owns. An ownership cycle that a second field owns into stays sealed and doesn't lock the window.
  It covers a widget whose secure focus stop a child publishes, and a container that catches a
  child's build panic, with the siblings after it. A plain sibling of a secure field keeps writing.
- `tests/own_node_edits.rs` checks that a widget's edits to its own nodes never unseal them. A
  field it turns plain gets its secure role back, a sealed node it detaches from its field stays
  below it, and a node whose parent it clears gets it back.
- `tests/secure_bubbling.rs` checks that a secure field's character keys, space bar, text, paste
  and IME events stop without bubbling while shortcuts and `Tab` still work.
- `tests/pointer_capture.rs`, `tests/cursor_reset.rs`, `tests/cursor_in_event.rs` and
  `tests/cursor_recovery.rs` cover pointer capture and cursor resets. A capture ends at the release
  of its own button or the held button of a drag, or at an explicit release. It also ends when the
  window loses focus or when a resize drops its widget. Cursor resets follow `set_focus`, a release
  outside a capturing widget, a hover exit onto a sibling and panic recovery. A reset raised during
  an event wins over the cursor a widget chose in it.
- `tests/tall_viewport.rs` compares window and dialog sizing and checks a menu anchor in a tall
  window. It exercises table and rail heights on both sides of 8,192 points and at the boundary.
- `tests/table.rs`, `tests/table_selection.rs`, `tests/table_revision.rs`, `tests/table_visual.rs`,
  `tests/table_focus.rs`, `tests/table_resize.rs`, `tests/table_resize_bounds.rs` and
  `tests/table_resize_requests.rs` cover 10,000-row virtualization, hostile text isolation,
  key-based selection, revision-cached O(1) reconciliation, active-row visibility, focus and check
  marks, empty-size focus stops, persistent header focus, bounded column shrinking and cancelable
  resizing. `tests/table_keyboard.rs`, `tests/table_a11y.rs`, `tests/table_a11y_actions.rs`,
  `tests/table_a11y_budget.rs`, `tests/table_status.rs`, `tests/table_scroll.rs`,
  `tests/table_scroll_keep.rs` and `tests/table_hidden.rs` cover header Tab navigation, keyboard
  sorting and resizing, `ScrollToRow`, row and root accessibility actions, accessibility publish
  byte budgets and cell caching, row toggling, status rows and status command disabling, actions
  refused while the table is hidden, saturating `PageDown`, wheel-scroll preservation, `f64`
  precision at extreme row counts and scroll bubbling.
- `tests/label.rs`, `tests/button.rs`, `tests/text_field.rs`, `tests/text_field_a11y.rs`,
  `tests/secure_field.rs`, `tests/secure_wiping.rs` and `tests/widget_regressions.rs` cover event
  wiping, `Label`, `Button`, `TextField` and `SecureTextField`. Unit tests in `render_glyph.rs` and
  `widgets/secure_field/tests.rs` verify uncached single-glyph drawing, bounded dashed borders and
  `ofw-secret` drop-hook wiping on backspace, `clear`, drop and panic unwind.
- `tests/widget_goldens.rs` verifies exact 1x and 2x PNG frames in `tests/screens/` and the
  canonical accessibility tree fixture in `tests/trees/basic_widgets.json`.
- `tests/side_rail.rs`, `tests/header_and_status.rs`, `tests/signer_tile.rs`, `tests/tx_diagram.rs`,
  `tests/dialog.rs` and `tests/menu.rs` cover the composite chrome widgets.
  `tests/chrome_escape.rs` checks escaped names, device metadata, recovery text and live argument
  limits. It compares painted frames with the same labels written with literal lozenges.
  `tests/signer_tile_names.rs` checks that a tile rebuilt on the same ids with a nickname that
  spells a token or the truncation notice announces its new group name. The selection control
  keeps its slot name. A nickname beginning with spacing marks also keeps the full slot number.
  `tests/chrome_callbacks.rs`,
  `tests/dialog_regressions.rs`, `tests/dialog_focus_regressions.rs`,
  `tests/column_width_regressions.rs`, `tests/menu_regressions.rs`, `tests/menu_submenu_hit.rs`,
  `tests/menu_layer_regressions.rs`, `tests/menu_command_paths.rs`, `tests/menu_reserved_keys.rs`,
  `tests/overlay_reopen.rs`, `tests/menu_opener_alias.rs`, `tests/amount_whole.rs`,
  `tests/clipped_controls.rs`, `tests/status_bar_state.rs`, `tests/dialog_scroll_focus.rs`,
  `tests/dialog_secure_wrapper.rs`, `tests/dialog_behind_modal.rs`, `tests/menu_named_restore.rs`,
  `tests/reserved_chrome_ids.rs`, `tests/chrome_widgets_regressions.rs`,
  `tests/chrome_bar_regressions.rs`, `tests/tx_diagram_regressions.rs`,
  `tests/tx_diagram_identifiers.rs`, `tests/tx_diagram_paging_regressions.rs` and
  `tests/tx_diagram_pages.rs` cover callbacks, modal focus and scrolling, a dialog under another
  modal, named and aliased popup return stops, menu stacking, clamping, whole amounts, transaction
  identifiers and transaction paging. Unit tests in `widgets/whole.rs`,
  `widgets/tx_diagram/pages.rs`, `widgets/tx_diagram/paint_text.rs`, `render_path.rs`,
  `widgets/sats.rs` and `widgets/live_queue_tests.rs` check amount wrapping, page runs, pager
  labels, scaled path fills, BIP-141 fee-rate rounding and live speech priority.
- `tests/chrome_goldens.rs` checks exact 1x and 2x PNG frames in `tests/screens/chrome-*.png`,
  canonical accessibility tree snapshots in `tests/trees/chrome_*.json` and the 200-percent text
  scale and reduced-motion scene matrix. By the macOS bridge's hit rules, a point on a diagram box's
  top line finds its painted identifier, and a point on its amount finds its `Amount` node.
