# Focus and reveal

This note specifies keyboard focus management and the truncated-name reveal view for `ofw-ui`. It
builds on [../modules/ofw-ui.md](../modules/ofw-ui.md),
[wallet-accessibility.md](wallet-accessibility.md),
[decision 47](../decisions.md#47-the-toolkit-places-every-widget-and-routes-input-by-publisher) and
[decision 50](../decisions.md#50-focus-moves-by-one-ordered-rule-set).

The chrome review of PR #56 found seven focus defects across dialogs, popup menus and fallback
headings. Truncated accessible names also end with
` [label truncated, full sanitized label available]`. No view displays that full sanitized label.
This design replaces the ad-hoc focus paths with one ordered rule set and defines the reveal dialog
and its build plan.

## Findings

Seven focus findings from the PR #56 chrome review drive the ordered rule set.

- **F1.** Closing a laid-out `Dialog` opened with `open_from(None)` queues `Some(None)` in
  `DialogSheet::close`. `apply_focus_pair` accepts `Some(None)` as a clear and skips the initial
  focus of a second `Dialog` opened in the same `update_root` callback.
- **F2.** `DialogSheet::resolve_initial_focus` clears `needs_initial_focus` on every open dialog,
  even while another modal covers the sheet or the window is locked. The uncovered dialog loses
  initial focus later. Opening or updating a covered dialog also triggers `Reveal::Force` and snaps
  the active upper dialog's wheel scroll.
- **F3.** Closing a no-opener `Dialog` (`open_from(None)`) or plain `MenuLayer`
  (`open_at(..., None)`) queues `Some(None)` as a primary focus request. Every close and cancel
  path emits that clear. A covered lower overlay closing in `update_root` strips focus from an open
  upper modal, and a closing cover overrides an uncovered dialog's initial focus.
- **F4.** Closing a no-opener popup or upper dialog over a quiet dialog leaves the uncovered dialog
  with `app.focus() == None`. Focus stays empty even after the dialog offers its fallback heading
  again.
- **F5.** `sync_menu_layer_restore_focus` walks `children_mut()` only before layout. A `MenuLayer`
  revealed during layout, such as inside `Header::with_action` from zero size, publishes with an
  unsettled held return stop and drops that stop on `Escape`.
- **F6.** `LayerState::mark_open` keeps one older unresolved `Held` entry ahead of the immediately
  replaced opening. Switching openers `A`, `B`, `A` in one update matches `A` against the older
  entry and resurrects `A`'s earlier named return stop even though `B` intervened.
- **F7.** When content inside an open dialog gains a stop without `Dialog::set_content`,
  `offer_fallback_headings` drops the heading's `States::FOCUSABLE` bit and `reconcile` clears
  focus to `None`. When a dialog's only focused stop leaves the order (disabled, removed or
  sealed), `reconcile` also clears focus to `None` instead of focusing the offered heading.

## Focus

### Ownership

`App` owns keyboard focus through `FocusManager` (`current: Option<NodeId>` and `changes: u64`).
`App` also records `prev_modals: Vec<NodeId>`, the bottom-to-top list of `States::MODAL` node ids
published in the previous unlocked snapshot. Widgets never mutate `FocusManager` directly. Widgets
queue typed focus intents, mark modal initial focus pending, or append popup transitions. `App`
resolves focus once per publish through one ordered rule set.

### Stack

Every open `DialogSheet` (`Role::Dialog` or `Role::AlertDialog`) and every open popup `Menu`
(`Role::Menu`) publishes `States::MODAL`. In an unlocked snapshot, the `States::MODAL` nodes in
`snapshot.nodes` define the modal stack from bottom to top. `Dialog` and `MenuLayer` build
`background` before their overlay child, and `DialogSheet` builds its modal node before `content`.
Outer and lower modals therefore always precede inner and upper modals.

The **active modal** is the last `States::MODAL` node in `snapshot.nodes`, matching
`focus::modal_scope_of`. When no node carries `States::MODAL`, the normal window scope holds focus.
An open modal is **covered** when any of these four conditions hold.

- The published snapshot is locked (`snapshot.locked` is true).
- Its live modal node is absent from `snapshot.nodes`.
- Its live modal node sits outside `modal_scope(snapshot)`.
- Its live modal node carries `States::DISABLED` or `States::INACCESSIBLE`.

One shared helper checks whether a modal node is the active modal. Fallback heading offers, modal
initial focus, modal focus continuity and dialog scroll resets all read that helper.

### Intents

`ofw-ui` replaces the untyped `Option<Option<NodeId>>` primary and fallback pair with distinct
focus intent kinds.

- **Explicit (`Explicit(Option<NodeId>)`).** Direct user, API, accessibility-action and callback
  requests produce explicit intents. Sources include `App::set_focus`, `Tab` and `Shift+Tab`,
  `A11yAction::Focus`, `EventCx::request_focus` inside `event` and callbacks (`on_press`,
  `on_toggle`, `on_select`, `on_command`, `on_cancel`), and `Widget::take_focus_request` from
  non-overlay widgets. `App::set_focus(target)` forwards `Explicit(resolved)` into `publish` so an
  explicit `None` stops at Rule 2 instead of triggering Rule 6. `Explicit(None)` is a deliberate
  request to clear focus.
- **Close restore (`CloseRestore { modal: NodeId, target: RestoreTarget }`).** Overlay close paths
  produce close-restore intents through a crate-internal drain separate from
  `Widget::take_focus_request`. `DialogSheet::cancel_in_event` writes `pending_close_restore`
  instead of calling `EventCx::request_focus`, so an `on_cancel` handler calling
  `cx.request_focus` emits `Explicit` and overrides restoration.
  - `RestoreTarget::Node(NodeId)` returns focus to a remembered dialog opener or popup return stop.
  - `RestoreTarget::ExplicitClear` clears focus only when `MenuLayer::open_at_with_focus(..., None)`
    explicitly named `None`.
- **No intent.** Closing a `Dialog` opened with `open_from(None)` or a `MenuLayer` opened with
  plain `open_at(..., None)` queues no `CloseRestore`.

Public `Widget::take_focus_request(&mut self) -> Option<Option<NodeId>>` keeps its signature for
buttons, check boxes, rails, menu command callbacks and custom widgets, and maps to `Explicit`.

### Initial focus

`DialogSheet` and `MenuLayer` both resolve initial focus in the same post-build step.
`MenuLayer::layout` computes only panel geometry and never clears `needs_initial_focus` or writes
`Menu::pending_focus`.

`DialogSheet` sets `needs_initial_focus = true` on `open_from` and on `Dialog::set_content` while
open. `MenuLayer` sets `needs_initial_focus = true` on `open_at`, on `open_at_with_focus`, and when
`track_menu` observes a replaced `Menu` id. Reopening either overlay in the turn that closed the
overlay clears `pending_close_restore` and arms `needs_initial_focus = true`.

Only the active modal evaluates `needs_initial_focus`. Covered modals and modals under a window
lock preserve `needs_initial_focus = true` and emit no scroll reset. When the active modal resolves
initial focus, `App` clears `needs_initial_focus = false` and selects its entry stop from `order`.

- A `DialogSheet` chooses `live_heading` when `focus_heading_first` is true and `live_heading` sits
  in `order`. Otherwise `DialogSheet` chooses the first stop in `order` under `live_sheet` other
  than `live_heading`. When no content stop sits in `order`, `DialogSheet` chooses `live_heading`
  if the fallback heading offer placed `live_heading` in `order`.
- A `MenuLayer` chooses `live_menu_id` when `live_menu_id` sits in `order`.

When an `Explicit` intent or a valid `RestoreTarget::Node` lands focus, `App` clears
`needs_initial_focus = false` on the active modal. A later publish then keeps the landed focus.

### Return focus

`App` filters `CloseRestore` entries against `prev_modals` and the new `active_modal`.

- When `active_modal` is `Some(new_top)` and `new_top` did not appear in `prev_modals`, `new_top`
  is a newly opened modal. `App` discards every `CloseRestore` so the new modal starts on its
  initial focus.
- When `active_modal` is `Some(top)` at index `k` in `prev_modals`, every modal in
  `prev_modals[..k]` was covered beneath `top`. `App` discards `CloseRestore` entries from those
  covered modals and from any overlay absent from `prev_modals`. Only overlays in
  `prev_modals[(k + 1)..]` are eligible, tried in reverse stack order from top to bottom.
- When `active_modal` is `None`, every closing overlay in `prev_modals` is eligible, tried from top
  to bottom.

For each eligible entry in top-to-bottom order, `RestoreTarget::Node(id)` resolves
`live = id_map.resolve_live(id)` and applies when `order.contains(&live)`. If `live` is absent from
`order`, `App` rejects that entry and continues down the closing stack.
`RestoreTarget::ExplicitClear` waits until after active-modal initial focus, so closing an old
popup never suppresses a newly opened or uncovered dialog.

### Popup settlement

`MenuLayer::open_at`, `open_at_with_focus` and `close` run without `&NodeIdMap`. `LayerState`
therefore stores the last settled state (`settled: Option<SettledStop>`) plus a FIFO vector
`transitions: Vec<PopupTransition>` recorded since the last settlement. Each transition is either
`Open { opener: Option<NodeId>, restore: Option<NodeId>, explicit: bool }` or `Close`.

Pushing an explicit `Open` clears prior queued transitions because an explicit call replaces any
inherited return stop. Pushing a plain `Open` whose raw `opener` matches a trailing `Open`'s raw
`opener` updates the trailing entry in place.

`App` settles every reachable `MenuLayer` through `sync_menu_layer_restore_focus` with `&NodeIdMap`
and the pre-turn `(focus, owner)` at three points.

1. Before `root.layout()` in `initial_focus_and_snapshot` and `layout_tree`.
2. After `root.layout()` in `initial_focus_and_snapshot` and `layout_tree`, settling popups that
   layout revealed inside containers such as `Header::with_action` or `SignerTile`.
3. Before draining queues on events and accessibility actions, settling same-event open and close
   sequences before producing `CloseRestore`.

Settlement replays `transitions` in FIFO order from `settled` and drains `transitions`.

- On `Open { opener, restore, explicit }` with `explicit == true`, current state becomes
  `(opener, restore, named = true)`.
- On a plain `Open` (`explicit == false`), settlement checks whether `opener` matches the preceding
  state's opener via `same_widget`. On a match, state keeps `(Some(op), prev_stop, prev_named)`.
  Otherwise continuity breaks and state becomes `(opener, restore, named = false)`.
- On `Close`, settlement maps current state into `pending_close_restore`: `RestoreTarget::Node` for
  `Some(id)`, `RestoreTarget::ExplicitClear` for named `None`, or none otherwise. Every popup close
  path (`close`, `sync_menu_close` and outside click) appends `Close` before replay runs, tagging
  the restore with `focused_menu.unwrap_or(menu.id())` to match `prev_modals`. Settlement keeps
  the pre-close state only for a later `Open` in the same transition batch. If the popup ends
  closed, `settled` clears to `None`.

After replay, an open popup with `needs_initial_focus == true` and `named == false` checks the
pre-turn focus owner. When `same_widget` matches `opener` and that owner, the popup learns
`prev_focus` as its return stop. `same_widget` compares raw equality, `NodeIdMap::resolve_live`
equality and `NodeIdMap::same_key`.

### Missing targets

Targets disappear in four cases, each with one deterministic outcome.

- **Missing opener.** When an opener was removed, disabled, sealed or covered by a modal,
  `id_map.resolve_live(opener)` leaves `order`. Close restoration rejects the target and falls
  through to the next closing overlay, active-modal initial focus, active-modal continuity or
  reconcile.
- **Withdrawn heading offer.** When a quiet dialog's content mutates in place and publishes a focus
  stop without `Dialog::set_content`, `offer_fallback_headings` omits `States::FOCUSABLE` from the
  heading. The focused heading leaves `order`, and active-modal continuity moves focus to the first
  non-heading stop under the sheet.
- **Vanished dialog stop.** When the focused stop inside an active dialog is disabled, removed or
  sealed, that stop leaves `order`. If no content stop remains, `offer_fallback_headings` marks the
  heading focusable. Active-modal continuity moves focus to the next surviving stop or to the
  offered heading.
- **Missing or switched popup stop.** When a popup's opener leaves and returns across updates,
  `NodeIdMap::same_key` keeps the learned or named stop across the gap. When the opener switches to
  `B` and later back to `A`, FIFO replay breaks continuity at `B` and forgets `A`'s earlier named
  stop. When the return stop is absent on close, close restoration rejects the stop and falls
  through.

### Publish order

Every publish in `App` runs these steps in order.

1. Reserve widget ids (`reserve_widget_ids`).
2. Settle reachable `MenuLayer` transition logs, run `root.layout`, settle pointer capture and
   settle reachable `MenuLayer` transition logs again.
3. Drain `Explicit` focus requests and overlay `CloseRestore` entries (after settling any pending
   `MenuLayer` transitions on event and action paths).
4. Reserve widget ids again and run `build_raw_snapshot` (placement, duplicate-id lock check,
   `prune_relations`, `seal_secure_fields`, `expose_focus_actions`, `apply_modal_isolation`,
   `strip_blocked_actions`, `reach_of` and `offer_fallback_headings`).
5. Collect `order = build.focus_order(&next)`, `next_modals` and `active_modal`.
6. Execute the ordered focus rules (Rules 1 to 7 below) to produce `next_focus` and `modal_reset`.
7. Run focus-entry scroll reveal for composites when `prev_focus != next_focus`. Then run
   `maybe_scroll_dialog` with `Reveal::for_publish(moved, change.wheel)`, where `moved` is
   `focus_changed || prev_focus != next_focus || change.scroll_focus || modal_reset`.
8. Run `apply_focus_to_snapshot`, update `focus_changes` on secure turns, diff against
   `self.snapshot`, commit `next` and `prev_modals = next_modals`, sync pointer capture and forget
   unheld retired secure ids.

## Rules

Rules 1 to 7 run in strict top-to-bottom priority during step 6 of every publish. The first rule
that decides focus ends step 6. Rules 8 to 12 govern modal eligibility, scroll reveal, popup
settlement and composite focus entry.

| Rule | Case | Action | Findings |
| --- | --- | --- | --- |
| 1 | Window lock (`next.locked`) | Clear focus to `None`, drop queued intents, keep `needs_initial_focus` intact and skip scroll | F2 |
| 2 | Explicit intent (`Explicit`) | Apply `Some(id)` when `resolve_live(id)` sits in `order`, or clear focus on `None`, then clear `needs_initial_focus` on `active_modal` | F1, F3 |
| 3 | Eligible `RestoreTarget::Node` | Walk closing overlays strictly above `active_modal` (none when `active_modal` is new) top to bottom, focus the first live target in `order` and clear `needs_initial_focus` on `active_modal` | F1, F3, F4 |
| 4 | Active modal `needs_initial_focus` | Evaluate `active_modal` alone, clear `needs_initial_focus`, focus its entry stop and set `modal_reset = true` | F1, F2, F4 |
| 5 | Eligible `RestoreTarget::ExplicitClear` | Clear focus to `None` when an eligible closing overlay explicitly named `None` through `open_at_with_focus` | F1, F3, F4 |
| 6 | Active modal focus continuity | When `active_modal == Some(m)`, `order` is nonempty, current focus is outside `order` and either `prev_focus.is_some()` or `prev_modal != Some(m)`, focus `m`'s entry stop and set `modal_reset = true` | F4, F7 |
| 7 | Reconcile | Keep current focus when inside `order`, else clear focus to `None` | F1, F3 |
| 8 | Active-modal eligibility | Treat a modal as active only when unlocked, at the top of `States::MODAL`, and neither `DISABLED` nor `INACCESSIBLE`, sharing this check across heading offers, Rule 4 and Rule 6 | F2, F4 |
| 9 | Dialog scroll reveal | Set `modal_reset = true` only from Rule 4 or Rule 6 on `active_modal` and never force scroll from a covered dialog | F2 |
| 10 | Popup settlement timing | Run `sync_menu_layer_restore_focus` before layout, after layout and before draining queues, and remove focus mutation from `MenuLayer::layout` | F5 |
| 11 | Popup opener continuity | Replay `LayerState` transitions in FIFO order with `&NodeIdMap`, preserving stop and `named` only across an unbroken chain of `same_widget` openers | F6 |
| 12 | Composite focus entry | When focus enters a `Menu`, `SideRail` or `Table` (`prev_focus != next_focus`), scroll its active item or row into view while keeping wheel scroll intact when focus stays unchanged | D1 |

Three edge cases confirm that Rules 1 to 7 match existing toolkit contracts.

- **Explicit clear inside an open modal.** Calling `App::set_focus(None)` while a dialog or popup
  is open triggers Rule 2 and sets focus to `None`. On a later hover publish where `prev_focus` is
  already `None` and `prev_modal == active_modal`, Rule 6 does not fire and focus stays `None`.
- **Two overlays closing in one update.** Suppose an upper overlay opened from a control inside a
  lower overlay, and both close in one update. Rule 3 tries the upper opener first, rejects that
  missing control, and then restores the lower overlay's background opener.
- **Same-turn open and close.** An overlay opened and closed in one update never appeared in
  `prev_modals`. That overlay fails Rule 3 and Rule 5 eligibility, so the cycle leaves focus
  unchanged.

## Reveal

### Trigger

`access_escape` adds `a11y_name_info(prefix, label, max_chars) -> EscapedName`, returning the
escaped `text`, a `truncated: bool` flag and a `has_escapes: bool` flag. `a11y_name` returns
`text`. When `truncated` is true, `text` ends with
` [label truncated, full sanitized label available]` without splitting a token.

`access_escape_pages` adds full escaping for the details view. It caps input at `MAX_REVEAL_BYTES`
(`65_536` bytes, matching the 64 KiB parser limit in
[wallet-accessibility.md](wallet-accessibility.md)) on a UTF-8 scalar boundary. It also counts
hidden or replaced characters and records omitted bytes past the cap.

### Access

Three input paths reach the full sanitized label from any truncated `SignerTile` name. The same
callback and custom-action pattern extends to `Header`, `StatusBar`, `Table` and `Menu` when those
widgets adopt `a11y_name`.

- **Rule R1, inline button.** When `truncated` is true on a `SignerTile`, the tile displays a
  `Button` labelled `Full label` with accessible name `Full label for Signer <slot>`. The button
  uses fixed trusted words and the slot number, never the untrusted nickname. The button measures
  at least 32 by 32 logical points and sits in `Tab` order after the check box and before
  `Show QR`. The button obeys the tile's `encloses` visibility rule and reserves its id through
  `published_ids`. A pointer user left-clicks the button. A keyboard user reaches the button with
  `Tab` and presses `Enter` or `Space`. Both paths open the reveal dialog with the button's
  `NodeId` as `opener`.
- **Rule R2, assistive custom actions.** Every node whose accessible name is truncated exposes two
  `CustomAction` entries: `show_full_label` (`Show full label`) and `show_code_points`
  (`Show code points`). On `SignerTile`, both the `Role::Group` node and the `Role::CheckBox` node
  expose these actions when truncated. When `truncated` is false and `has_escapes` is true (such as
  an unsupported glyph drawn as `◊`), both nodes still expose `show_code_points`. A VoiceOver user
  opens the Actions Rotor (`VO+Cmd+Space`) on the truncated node and runs either action. The user
  can also navigate to `Full label for Signer <slot>` and press `VO+Space`. A `Role::Group` is not
  focusable, so a custom action on the group passes the check box id (or the visible `Full label`
  button id) as `opener`. Closing the dialog then restores focus to a valid stop under Rule 3.
- **Rule R3, host callback.** `SignerTile::on_reveal_label` delivers a `RevealRequest` carrying the
  trusted context title, raw label, focusable `opener` and requested `RevealMode` (`Sanitized` or
  `CodePoints`). The screen opens a modal `Dialog` hosting `LabelDetailsDialog` with
  `dlg.open_from(Some(req.opener))`. Composite widgets without space for row buttons trigger
  `RevealRequest` from `Menu`, `Shift+F10`, a context menu item and the two custom actions.

### Content

`LabelDetailsDialog` sits inside a standard modal `Dialog` (`DialogKind::Standard`,
`focus_heading_first(true)`), following `ColumnWidthDialog`.

- **Title and description.** The dialog title uses trusted context only, such as
  `Full sanitized label for Signer 2`. Untrusted label text never appears in the title, button
  names or live speech. The linked description reads `Unverified label text.` followed by
  `Hidden characters and brackets appear as explicit tokens.`
- **Summary line.** One read-only `Role::Text` leaf displays trusted counts and page location, such
  as `420 characters, 3 hidden or replaced characters, page 1 of 2`. When the raw input exceeded
  65,536 bytes, the summary appends the omitted byte count.
- **Sanitized text mode.** Under `RevealMode::Sanitized`, both paint and accessibility show escaped
  ASCII tokens (`[LF]`, `[U+202E RLO]`, `[U+005B]`, `[U+XXXX]`) with zero lozenges and zero raw
  control bytes. Text pages in chunks of at most `REVEAL_PAGE_SCALARS` (`1_000` Unicode scalar
  values), matching [wallet-accessibility.md](wallet-accessibility.md). Page breaks never split a
  bracket token. Only the active page publishes a read-only `Role::Text` node (`States::READ_ONLY`,
  name `Sanitized label, page k of N`, `value` and `text` set). That node wraps to the dialog width
  and supports VoiceOver character and word navigation without text edits.
- **Code points mode.** Under `RevealMode::CodePoints`, each raw Unicode scalar renders on its own
  line as `<1-based index>. U+XXXX <glyph or token>`, for example `2. U+202E [U+202E RLO]` or
  `4. U+E000 [U+E000]`. Pages hold `REVEAL_CODEPOINTS_PER_PAGE` (`50`) raw scalars, naming the
  range in the summary (`Characters 1 to 50 of 210, page 1 of 5`). The active page publishes as one
  read-only `Role::Text` node (`States::READ_ONLY`, name `Code points, page k of N`, `value` and
  `text` set).
- **Controls.** After the focusable dialog heading, controls appear in `Tab` order.
  1. A mode switch button (`Show code points` or `Show sanitized text`) keeps one stable `NodeId`.
     Activating switches mode, resets to page 1 and keeps focus on the mode button. It also queues
     a polite announcement (`Code points, page 1 of 5` or `Sanitized label, page 1 of 2`).
  2. `Previous page` and `Next page` buttons appear only when `page_count > 1`. `Previous page`
     disables on page 1 and `Next page` disables on the last page. Activating updates the page,
     scrolls the card back to the chunk top and queues a polite announcement (`Page 2 of 4`). When
     pressing a paging button disables that button at a boundary, the widget calls
     `EventCx::request_focus` on the surviving paging button (Rule 2 and Rule 6).
  3. A `Close` button dismisses the dialog.
- **Read-only scope.** `LabelDetailsDialog` offers no clipboard copy button for untrusted text.
  Layout wraps across 100 to 200 percent text scale inside `Dialog`'s scrollable card and uses no
  motion.

### Closing

The reveal dialog closes through three standard `Dialog` paths.

- **Keyboard.** Press `Escape`, or press `Enter` or `Space` on the focused `Close` button.
- **Pointer.** Left-click the `Close` button. Clicking the backdrop outside the card does not close
  the dialog, preserving `Dialog`'s modal safety contract.
- **VoiceOver and AT-SPI.** Invoke `accessibilityPerformCancel` (`A11yAction::Cancel` on the dialog
  node) or press the `Close` button (`A11yAction::Press`).

Closing emits `CloseRestore { modal: sheet.id, target: RestoreTarget::Node(opener) }`. Rule 3
resolves `opener` through `NodeIdMap::resolve_live` and restores focus to the `Full label` button
or `SignerCheckBox`. If that tile left the tree while the dialog was open, Rule 3 rejects the
missing id and Rules 4, 6 or 7 apply.

## Accessibility

`ofw-ui` derives focus events in `access_diff.rs`: `StateChanged(old)` when the old node survives,
`FocusChanged(next.focus.unwrap_or(next.root))` and `ActiveDescendantChanged` for composites.
`ofw-mac` diffs `EffectiveTree` in `a11y/notify_state.rs` and coalesces modal background hiding
into `AXLayoutChanged` on the canvas view. The bridge posts `AXFocusedUIElementChanged` on the
effective element (`active_descendant` when exposed, else `focus`, else `NSApplication`). Explicit
`AppEffect::Announce` items post polite or assertive `AXAnnouncementRequested` notifications.

| Transition | Events | Bridge | Speech |
| --- | --- | --- | --- |
| Tab to plain control | `StateChanged(old)`, `FocusChanged(new)` | `AXFocusedUIElementChanged` on `new` | New control's role, label, value and state |
| Tab into scrolled composite | `FocusChanged(box)`, `ActiveDescendantChanged` | `AXLayoutChanged` if scrolled, `AXFocusedUIElementChanged` on active item | Active item's label, role and selection inside its landmark |
| Dialog opens on heading | `Created`, background `StateChanged`, `FocusChanged(heading)` | `AXLayoutChanged` on view, `AXFocusedUIElementChanged` on `heading` | Dialog context, description and heading title |
| Dialog opens on first control | `Created`, background `StateChanged`, `FocusChanged(stop)` | `AXLayoutChanged` on view, `AXFocusedUIElementChanged` on `stop` | Dialog context and focused control |
| Covered dialog opens, updates or closes | None on active modal | No focus notice, no active-scroll layout notice | Silence while active modal keeps focus |
| Cover closes over lower dialog | Upper `Destroyed`, lower `StateChanged`, `FocusChanged(target)` | `AXLayoutChanged` on view, `AXFocusedUIElementChanged` on `target` | Uncovered dialog and either restored opener or heading/first control |
| Top overlay closes to surviving opener | Modal `Destroyed`, background `StateChanged`, `FocusChanged(opener)` | `AXLayoutChanged` on view, `AXFocusedUIElementChanged` on `opener` | Invoking control on background screen |
| Top overlay closes without valid opener | Modal `Destroyed`, background `StateChanged`, `FocusChanged(root)` | `AXLayoutChanged` on view, `AXFocusedUIElementChanged` on `NSApplication` | Window context without pointing at a dead element |
| Heading offer withdraws or dialog stop vanishes | Heading/stop `StateChanged`, `FocusChanged(replacement)` | `AXLayoutChanged`, `AXFocusedUIElementChanged` on `replacement` | Replacement first control or newly offered fallback heading |
| Window locks then unlocks | `Destroyed` on lock, `Created` and `FocusChanged` on unlock | Elements retired on lock, `AXLayoutChanged` and `AXFocusedUIElementChanged` on unlock | Recovered modal or control focus once lock ends |
| Truncated signer tile focused | `FocusChanged(check)` | `AXFocusedUIElementChanged` on check box | Slot, escaped prefix, truncation notice, state and Rotor custom actions |
| Reveal dialog opens | `Created`, `FocusChanged(heading)` | `AXLayoutChanged` on view, `AXFocusedUIElementChanged` on `heading` | Trusted title (`Full sanitized label for Signer N`), description and heading |
| Reveal page or mode changes | `ValueChanged` on chunk, `Announcement`, optional `FocusChanged` at boundary | `AXValueChanged`, polite `AXAnnouncementRequested`, focus notice if button disabled | Fixed template (`Page 2 of 4` or `Code points, page 1 of 5`) with zero untrusted text |
| Reveal dialog closes | `Destroyed`, background `StateChanged`, `FocusChanged(opener)` | `AXLayoutChanged` on view, `AXFocusedUIElementChanged` on `opener` | `Full label for Signer N` button or `Select Signer N` check box |

Two bridge notes stay outside this design's `ofw-ui` focus changes.

- **Spoken token expansion.** `ofw-mac` (`a11y/element.rs`) currently forwards `node.name` verbatim
  to `accessibilityLabel`. VoiceOver reads bracket tokens such as `[U+202E RLO]` literally until a
  follow-up in `ofw-mac` maps tokens to spoken words (`right-to-left override`).
- **Linux AT-SPI parity.** Phase 6 maps `FocusChanged` to `Object:StateChanged:focused` (`1` on
  gained, `0` on lost) and `CustomAction` to `org.a11y.atspi.Action`. Read-only `TextInfo` chunks
  map to `org.a11y.atspi.Text` and polite page notices map to `Object:Announcement`.

## Tests

### Rules

Each rule has one dedicated test in `wallet/crates/ofw-ui/tests/focus_rules.rs` unless noted below.
Every test asserts both `app.focus()` and `app.a11y_snapshot().focus` and runs
`A11ySnapshot::validate()`.

1. `rule_01_lock_clears_focus_and_preserves_modal_initial_focus` opens a dialog during a
   duplicate-id lock, asserts `app.focus() == None`, clears the lock and checks dialog initial
   focus.
2. `rule_02_explicit_focus_request_beats_close_restore_and_modal_entry` checks `App::set_focus`,
   `on_command` and `on_cancel` requests against close restoration and modal entry, plus
   out-of-order fallthrough.
3. `rule_03_close_restore_unwinds_top_down_and_ignores_covered_closes` closes two stacked overlays
   together to restore the background opener, and closes a covered overlay without moving active
   focus.
4. `rule_04_only_active_modal_resolves_initial_focus` verifies that a covered `Dialog` and a
   covered `MenuLayer` both keep `needs_initial_focus` until uncovered and then take initial focus.
5. `rule_05_explicit_popup_none_clears_background_without_suppressing_new_dialog` checks that
   `open_at_with_focus(..., None)` clears focus on a background close yet yields to a new `Dialog`
   opened in the same update.
6. `rule_06_active_modal_recovers_focus_when_focused_stop_leaves_order` checks recovery on a
   withdrawn heading offer, on a disabled or sealed stop, and on an uncovered modal with a missing
   opener. It also verifies that focus stays `None` across a hover after `App::set_focus(None)`.
7. `rule_07_reconcile_clears_vanished_focus_outside_modals` verifies that removing a focused
   control on a plain screen or closing a no-opener dialog over a plain screen clears focus to
   `None`.
8. `rule_08_modal_eligibility_agrees_across_heading_initial_focus_and_continuity` verifies that a
   disabled, inaccessible or covered sheet never offers a heading, resolves initial focus or runs
   continuity recovery.
9. `rule_09_covered_dialog_never_forces_scroll_on_active_dialog` verifies that opening or updating
   a covered lower dialog leaves an active upper dialog's wheel scroll offset unchanged.
10. `rule_10_layout_revealed_popup_settles_before_publish_and_close` verifies that a popup revealed
    by `Header::layout` settles its aliased named stop before publication and restores that stop on
    `Escape`.
11. `rule_11_popup_transitions_replay_in_order_without_resurrecting_earlier_stop` verifies FIFO
    replay across `A` to `B` to `A`, aliased `A` chains, `A` close `A`, and `A` close `B` close
    `A`.
12. `rule_12_tab_into_scrolled_composite_reveals_active_item` checks that `Tab` into a scrolled
    standalone `Menu`, `SideRail` or `Table` reveals its active item. Wheel scroll stays unchanged
    while focus remains inside the composite.

### Regressions

These regression tests replay the exact sequences from F1 to F7.

- **F1 (`tests/focus_rules.rs`).**
  `f1_closing_no_opener_dialog_does_not_suppress_replacement_dialog_initial_focus` wraps an open
  `open_from(None)` dialog in a closed `focus_heading_first(true)` dialog. One `update_root` closes
  the inner dialog and opens the outer dialog, and the test asserts focus lands on the outer
  heading.
- **F2 (`tests/dialog_behind_modal.rs` and `tests/dialog_scroll_focus.rs`).**
  `f2_covered_dialog_keeps_initial_focus_across_popup_dialog_set_content_and_lock` tests opening a
  `focus_heading_first(true)` dialog under a popup, calling `set_content` under a popup, stacking
  two `open_from(Some(o))` dialogs and opening under a lock.
  `f2_covered_lower_dialog_open_and_set_content_preserve_upper_dialog_wheel_scroll` wheel-scrolls
  an upper dialog off its focused button, opens and updates the covered lower dialog, and asserts
  the upper `scroll_offset()` stays unchanged.
- **F3 (`tests/focus_rules.rs`).**
  `f3_closing_covered_no_opener_overlay_keeps_active_modal_focus` closes a covered `open_from(None)`
  dialog and a covered `open_at(..., None)` popup beneath an active modal and asserts active focus
  stays unchanged. `f3_closing_no_opener_popup_allows_new_dialog_initial_focus` closes a plain
  `open_at(..., None)` popup and opens a new `Dialog` in one `update_root` and asserts focus lands
  in the new dialog.
- **F4 (`tests/dialog_behind_modal.rs`).**
  `a_dialog_under_a_popup_menu_offers_its_heading_only_once_the_menu_closes` and
  `a_dialog_under_a_second_dialog_offers_its_heading_only_once_that_dialog_closes` add assertions
  that `app.focus()` and `snapshot.focus` equal the uncovered dialog's heading id once the cover
  closes.
- **F5 (`tests/menu_named_restore.rs`).**
  `f5_header_action_popup_settles_aliased_named_stop_on_first_and_later_layouts` puts the aliased
  named-stop `MenuLayer` in `Header::with_action` inside an open `Dialog`, constructs `App` with
  `App::with_id_map`, presses `Escape` and asserts focus restores `B`. A second case widens a
  narrow header via `App::resize` to reveal the popup and checks the same restore.
- **F6 (`tests/menu_named_restore.rs`).**
  `f6_switching_popup_openers_a_b_a_returns_to_a_instead_of_resurrecting_none` opens a popup for `A`
  with `open_at_with_focus(..., Some(a), None)` and publishes. One `update_root` calls plain
  `open_at(..., Some(b))` then plain `open_at(..., Some(a))`, and pressing `Escape` after publish
  restores focus to `a`.
- **F7 (`tests/focus_rules.rs`).**
  `f7_withdrawn_heading_offer_moves_focus_to_new_dialog_stop` opens a quiet dialog focused on its
  heading, mutates the content in place to publish a `Button`, and asserts focus moves to the
  button. `f7_sealed_or_disabled_last_dialog_stop_moves_focus_to_offered_heading` opens a dialog on
  one focused control, disables or seals that control in place, and asserts focus moves to the
  newly offered heading.

### Reveal tests

Unit, widget and bridge tests verify the reveal view (`wallet/crates/ofw-ui/tests/label_details.rs`,
`wallet/crates/ofw-ui/src/access_escape_tests.rs`, `wallet/crates/ofw-ui/tests/signer_tile_names.rs`
and `wallet/crates/ofw-mac/tests/a11y_semantics_text.rs`).

1. `reveal_r1_truncated_signer_tile_opens_details_by_keyboard_and_pointer` checks that a truncated
   nickname shows `Full label` (`Full label for Signer 2`) and opens `LabelDetailsDialog` by click
   and by `Tab` plus `Enter`. It asserts heading focus on open and button focus after `Escape` or
   `Close`.
2. `reveal_r2_custom_actions_open_sanitized_and_code_point_modes_with_focusable_opener` runs
   `A11yAction::Custom("show_full_label")` and `A11yAction::Custom("show_code_points")` on the
   `SignerTile` group and check box. It checks the opened mode and asserts focus returns to a valid
   stop on close.
3. `reveal_r3_label_details_pages_tokens_without_splitting_and_caps_64_kib` verifies 1,000-scalar
   sanitized chunks without split bracket tokens, 50-scalar `U+` code-point pages, and byte capping
   at 65,536 bytes with omitted-byte reporting.
4. `reveal_paging_handoff_keeps_focus_when_boundary_button_disables` steps to the last page and
   back to page 1 with `Enter`. Focus hands off to the surviving paging button and never drops to
   `None`.
5. `reveal_close_returns_focus_to_opener_and_recovers_when_opener_vanishes` verifies opener alias
   restoration and fallback reconciliation when the opener tile leaves the tree before close.
6. `reveal_dialog_wraps_at_200_percent_scale_and_passes_snapshot_validation` renders at 100 and 200
   percent text scale, checks zero lozenges in sanitized text, and validates every snapshot.
7. `reveal_a11y_events_emit_polite_page_speech_without_untrusted_text` asserts polite fixed-template
   announcements on mode and page switches containing zero bytes of the untrusted label.
8. `ofw_mac_reveal_custom_action_and_text_range_selectors` queries `accessibilityCustomActions` on
   a truncated `SignerTile` proxy and reads character ranges through `accessibilityStringForRange:`
   on the open `LabelDetailsDialog` text chunk in `ofw-mac`.

## Plan

Each step is one test-first commit that compiles, passes `cargo test --offline --locked` and passes
`cargo clippy -D warnings`. Every touched Rust file stays within 300 lines and every function stays
within 30 lines.

| Step | Change | Files |
| --- | --- | --- |
| 1 | Share `is_active_modal`, guard `DialogSheet::resolve_initial_focus` and stop covered dialogs from forcing scroll (F2) | `wallet/crates/ofw-ui/src/focus.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/heading.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/sheet_nav.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/scroll.rs`, `wallet/crates/ofw-ui/tests/dialog_behind_modal.rs`, `wallet/crates/ofw-ui/tests/dialog_scroll_focus.rs` |
| 2 | Add typed focus intents (`Explicit`, `CloseRestore`) and ordered modal-stack resolution in `app_focus.rs` (F1, F3, F4) | `wallet/crates/ofw-ui/src/app_focus.rs`, `wallet/crates/ofw-ui/src/app.rs`, `wallet/crates/ofw-ui/src/app_state.rs`, `wallet/crates/ofw-ui/src/app_publish.rs`, `wallet/crates/ofw-ui/src/app_queues.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/sheet.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/sheet_nav.rs`, `wallet/crates/ofw-ui/src/widgets/menu/layer.rs`, `wallet/crates/ofw-ui/src/widgets/menu/layer_state.rs`, `wallet/crates/ofw-ui/tests/dialog_behind_modal.rs`, `wallet/crates/ofw-ui/tests/focus_rules.rs` |
| 3 | Move `MenuLayer` initial focus to post-build Rule 4 and run settlement after layout and before queue drains (F5) | `wallet/crates/ofw-ui/src/app_focus.rs`, `wallet/crates/ofw-ui/src/app_publish.rs`, `wallet/crates/ofw-ui/src/app_queues.rs`, `wallet/crates/ofw-ui/src/widgets/menu/layer.rs`, `wallet/crates/ofw-ui/src/widgets/menu/layer_state.rs`, `wallet/crates/ofw-ui/tests/menu_named_restore.rs` |
| 4 | Replace single-slot `Held` in `LayerState` with a FIFO `PopupTransition` log (F6) | `wallet/crates/ofw-ui/src/widgets/menu/layer_state.rs`, `wallet/crates/ofw-ui/src/widgets/menu/layer.rs`, `wallet/crates/ofw-ui/tests/menu_named_restore.rs` |
| 5 | Add Rule 6 active-modal focus continuity for withdrawn heading offers and vanished dialog stops (F7) | `wallet/crates/ofw-ui/src/app_focus.rs`, `wallet/crates/ofw-ui/src/app_publish.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/sheet_nav.rs`, `wallet/crates/ofw-ui/tests/focus_rules.rs` |
| 6 | Reveal active descendants when Tab enters scrolled `Menu`, `SideRail` and `Table` composites (Rule 12) | `wallet/crates/ofw-ui/src/app_focus.rs`, `wallet/crates/ofw-ui/src/app_publish.rs`, `wallet/crates/ofw-ui/src/widgets/menu.rs`, `wallet/crates/ofw-ui/src/widgets/side_rail.rs`, `wallet/crates/ofw-ui/src/widgets/table.rs`, `wallet/crates/ofw-ui/tests/focus_rules.rs` |
| 7 | Add `EscapedName`, full token escaping, 1,000-scalar token-safe paging and `U+` code-point pages | `wallet/crates/ofw-ui/src/access_escape.rs`, `wallet/crates/ofw-ui/src/access_escape_pages.rs`, `wallet/crates/ofw-ui/src/access_escape_tests.rs` |
| 8 | Add `Button::set_label` and `with_a11y_name` and implement `LabelDetailsDialog` inside `Dialog` | `wallet/crates/ofw-ui/src/widgets/button.rs`, `wallet/crates/ofw-ui/src/widgets/dialog.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/label_details.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/label_details_view.rs`, `wallet/crates/ofw-ui/src/widgets/mod.rs`, `wallet/crates/ofw-ui/src/lib.rs`, `wallet/crates/ofw-ui/tests/label_details.rs` |
| 9 | Split `SignerTile` layout, wire `Full label`, custom actions and `on_reveal_label`, add `ofw-mac` checks and update module docs | `wallet/crates/ofw-ui/src/widgets/signer_tile.rs`, `wallet/crates/ofw-ui/src/widgets/signer_tile/info.rs`, `wallet/crates/ofw-ui/src/widgets/signer_tile/check.rs`, `wallet/crates/ofw-ui/src/widgets/signer_tile/layout.rs`, `wallet/crates/ofw-ui/src/widgets/signer_tile/paint.rs`, `wallet/crates/ofw-ui/tests/signer_tile_names.rs`, `wallet/crates/ofw-ui/tests/label_details.rs`, `wallet/crates/ofw-mac/tests/a11y_semantics_text.rs`, `doc/modules/ofw-ui.md` |
