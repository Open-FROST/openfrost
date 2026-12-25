# Focus

**Status: draft (Dan, 2026-12-22).** Three review rounds found exact event sequences that this
design does not yet handle, such as a deferred reveal replayed during pointer capture, a locked
publish that overwrites a return target, and an ineligible top modal. The build turns each sequence
into a regression test and must pass all of them. The design changes where a test shows it is wrong.

This note specifies keyboard focus management for `ofw-ui`. It builds on
[../modules/ofw-ui.md](../modules/ofw-ui.md), [wallet-accessibility.md](wallet-accessibility.md),
[decision 47](../decisions.md#47-the-toolkit-places-every-widget-and-routes-input-by-publisher) and
[decision 50](../decisions.md#50-focus-moves-by-one-ordered-rule-set). The chrome review of PR #56
found eight focus defects across dialogs, popup menus, fallback headings and scrolled composites.
This design replaces those ad-hoc focus paths with one ordered rule set.

The full-label reveal view gets its own design later. `ofw-app` already has a paged sanitized-name
inspector with a code-point view built on `LabelPage`
([../modules/ofw-app.md](../modules/ofw-app.md), [../modules/ofw-ui.md](../modules/ofw-ui.md)). The
later reveal design should build on that inspector.

## Findings

- **F1.** Closing a laid-out `Dialog` opened with `open_from(None)` queues `Some(None)` in
  `DialogSheet::close`. `apply_focus_pair` clears focus and skips a replacement dialog's initial
  focus opened in the same `update_root`.
- **F2.** `DialogSheet::resolve_initial_focus` clears `needs_initial_focus` while another modal
  covers the sheet or the window is locked. Updating a covered dialog also forces `Reveal::Force`
  and snaps the active upper dialog's wheel scroll.
- **F3.** Closing a no-opener `Dialog` or plain `MenuLayer` queues `Some(None)` as a primary
  request. A covered lower close strips focus from an upper modal or overrides an uncovered
  dialog's initial focus.
- **F4.** Closing a no-opener overlay over a quiet dialog leaves `app.focus()` empty after the
  dialog offers its fallback heading again.
- **F5.** `sync_menu_layer_restore_focus` walks `children_mut()` only before layout. A `MenuLayer`
  revealed during layout inside `Header::with_action` drops its held return stop on `Escape`.
- **F6.** `LayerState::mark_open` keeps one older `Held` slot ahead of the replaced opening.
  Switching openers `A`, `B`, `A` in one update resurrects `A`'s earlier named return stop.
- **F7.** Withdrawing a fallback heading offer or removing a dialog's focused stop makes
  `FocusManager::reconcile` clear focus to `None` instead of moving focus inside the dialog.
- **F8.** Pressing `Tab` into a wheel-scrolled standalone `Menu`, `SideRail` or `Table` leaves the
  active item or row out of view.

## Ownership

`App` owns keyboard focus through `FocusManager` and one `FocusHistory` struct in `app_focus.rs`,
initialized by one helper from `App::with_id_map`. Widgets never mutate `FocusManager` directly.
They queue typed intents, mark initial focus pending or append popup transitions. `App` resolves
focus once per publish through one ordered rule set.

`ModalInstance { id: NodeId, gen: u64 }` identifies one continuous modal opening. `DialogSheet`
takes a fresh, process-wide opening number on each closed-to-open transition and on
`Dialog::set_content` while open. `MenuLayer` takes one on every closed-to-open transition. A
reconstructed dialog can reuse all of the old ids, so a per-widget counter would collide.
Custom `States::MODAL` hosts use `gen = 0`. The `same_modal_instance` check requires equal
generations and `same_widget(a.id, b.id, id_map)`.

- **`prev_modals: Vec<ModalInstance>`.** This vector stores bottom-to-top `States::MODAL` instances
  from the last unlocked publish. Step 8 updates `prev_modals` only when `!next.locked`, matching
  `clean_records`, so an overlay closing on unlock can restore its opener. A close during a locked
  publish loses its return intent under Rule 1. Unlock never replays that close.
- **`prev_modal: Option<ModalInstance>`.** This field stores the eligible active modal from Step 5
  of the previous publish. Step 8 updates `prev_modal` on every publish, clearing `prev_modal` on a
  lock, plain screen or ineligible top modal.
- **`prev_focus: Option<(NodeId, NodeId)>`.** Store the focused stop and its owner's raw widget
  id at commit. Every settlement pass reads this pair, even during a scroll rebuild. A locked
  publish clears the pair.
- **`prev_order: Vec<NodeId>`.** This vector stores the focus order from the last unlocked publish.
  Rule 6 and `TabMove` read `prev_order` when the previously focused stop left `order`.
- **`explicit_clear: bool`.** This flag stays true only while Rule 2's deliberate `Explicit(None)`
  holds inside an unchanged active modal. Any focus gain, modal change, lock or plain screen resets
  `explicit_clear` to `false`.
- **`interrupted_tab: Option<TabMove>`.** Keep the queued direction across a panic in the drains,
  layout or build before Step 6. Only `republish` can resume the interrupted traversal. Step 6
  clears the direction on every decision, including a lock, before any scroll rebuild.
- **`pending_post_capture_reveal: bool`.** This flag marks a focus reveal deferred by live pointer
  capture in Step 7. Ending capture replays the reveal unless a wheel scroll or focus clear
  intervened.

## Stack

Open `DialogSheet` and popup `Menu` nodes publish `States::MODAL`. In an unlocked snapshot,
`States::MODAL` nodes in `snapshot.nodes` form the modal stack from bottom to top. The last node
in that stack is the structural **top modal** (`top_modal`), matching `focus::modal_scope_of`. It
traps traversal and bounds close restores even when disabled or inaccessible. Only an empty stack
is a plain screen.

The **active modal** is the top modal if the snapshot is unlocked and the node is enabled and
accessible. An ineligible top leaves no active modal. A lower modal cannot take its place.
See [decision 58](../decisions.md#58-the-top-modal-bounds-traversal-and-return-focus).

One helper (`focus::is_active_modal`) checks active-modal eligibility for fallback headings, initial
focus, modal continuity and dialog scroll resets. Modal isolation (`apply_modal_isolation`,
`modal_scope`, `reach_of` and `check_a11y_gate`) stays universal for every `States::MODAL` node.
Automatic initial focus (Rule 4) and continuity recovery (Rule 6) apply only to **participating
overlays** (`DialogSheet` and `MenuLayer`). Custom `States::MODAL` hosts keep modal isolation and
manage child focus explicitly, preserving `tests/modal_hosts.rs`.

## Intents

`ofw-ui` replaces the untyped `Option<Option<NodeId>>` pair with typed focus intents. Public
`Widget::take_focus_request(&mut self) -> Option<Option<NodeId>>` keeps its signature and feeds
Tiers 2 and 4.

- **Explicit (`Explicit(Option<NodeId>)` and `TabMove { backwards: bool }`).** Rule 2 evaluates
  authorized candidates in one 4-tier total order.
  1. **Direct.** `App::set_focus` forwards `Explicit(resolved)` into `publish` when a valid target
     changes focus, keeping `LiveSpeech` drain and cursor flush intact. `A11yAction::Focus` keeps
     `resolve_a11y_focus_target` rejection and `active_descendant` resolution. Only the action
     publisher's authorized request can supply its direct target.
  2. **Callbacks and pre-layout requests.** `EventCx::request_focus` calls (including `ofw-app`'s
     `F6` landmark cycle) run in reverse call order. Authorized pre-layout `take_focus_request`
     values follow in reverse preorder. Keep every callback request, including those from
     accessibility actions. Check the entered caller and its keyboard reach in the published
     build when it calls. A later layout can remove that caller. A composition cancel delivered
     behind a modal gives its recipient no focus authority.
  3. **Tab traversal.** Unhandled `Tab` and `Shift+Tab` (without `ctrl`, `alt` or `cmd`) queue
     `TabMove { backwards }` on `EventOutcome` instead of mutating `FocusManager` in
     `app_keyboard.rs`. Popup `Tab` dismissal in `widgets/menu/nav.rs` stays unchanged. Rule 2 steps
     from `prev_focus` in the new `order`. If that stop vanished, scan `prev_order` in the requested
     direction with wraparound for a survivor. With no survivor or no previous focus, start at
     the first stop forward or the last stop backward. A queued traversal cannot enter a different
     top opening. `App::handle_event` returns `Handled::Yes` when traversal moved focus or the
     unlocked stack has a `top_modal`.
  4. **Post-layout widget requests.** Authorized `take_focus_request` values drained after layout
     run in reverse preorder.

  Each `take_focus_request` drain tags its value with the emitter's `(stack, slots)` path.
  Require completed placement (`records.placed`) and keyboard reach, including on plain screens.
  Use the pre-turn build for pre-layout drains and the new build for post-layout drains. A
  callback or pre-layout clear cannot cross into a different top modal. An authorized
  `Explicit(None)` sets `explicit_clear = active_modal.is_some()` and consumes pending entry on
  the active modal. `Explicit(Some(raw))` must resolve through `id_map.resolve_live` to a stop in
  the new order. A valid stop clears both flags. Rejected requests and an empty traversal leave
  both flags untouched and fall through.
- **Close restore (`CloseRestore`).** A separate internal walk drains the published opening,
  its `RestoreTarget` and the openings that may accept the return.
  `DialogSheet::cancel_in_event` and `cancel_from_a11y` arm `pending_close_restore` instead of
  calling `EventCx::request_focus`, so an `on_cancel` focus request beats restoration.
  - `RestoreTarget::Node(NodeId)` restores a dialog opener or a named popup stop from
    `MenuLayer::open_at_with_focus(..., Some(stop))`.
  - `RestoreTarget::OpenerOwned { opener_widget, stop }` restores an implicit or learned stop from
    plain `MenuLayer::open_at` after checking the stop owner or publisher in Rule 3.
  - `RestoreTarget::ExplicitClear` clears focus on a plain screen when `open_at_with_focus` named
    `None`.
- **No intent.** Closing a `Dialog` opened with `open_from(None)` or a `MenuLayer` opened with
  plain `open_at(..., None)` emits no `CloseRestore`.

## Overlays

### Initial focus

`DialogSheet` and `MenuLayer` resolve initial focus in Rule 4. `MenuLayer::layout` applies the
opener and anchor and computes panel geometry. It queues no focus request. `DialogSheet` arms
`needs_initial_focus` on `open_from` and on `Dialog::set_content` while open. `MenuLayer` arms
`needs_initial_focus` on `open_at`, `open_at_with_focus` and replaced `Menu` ids in `track_menu`.
Reopening either overlay in its closing turn clears `pending_close_restore` and arms
`needs_initial_focus`.

Only a participating `active_modal` evaluates `needs_initial_focus`. Covered and locked modals keep
the flag armed and trigger no scroll reset. `DialogSheet` picks `live_heading` when
`focus_heading_first` holds and `order` holds `live_heading`, else the first non-heading stop under
`live_sheet`, else an offered `live_heading`. `MenuLayer` picks `live_menu_id` when present in
`order`. Rule 4 clears `needs_initial_focus`, lands focus and sets `modal_reset = true` only when a
stop exists. When `order` is empty, Rule 4 keeps `needs_initial_focus = true` and
`modal_reset = false`. Rule 7 then drops stale focus. Valid Rule 2 intents and Rule 3 restores clear
`needs_initial_focus` on `active_modal`.

### Return focus and missing targets

Step 8 records `published_modal` and `published_restore` for each overlay in the unlocked stack.
A lock or a hidden host preserves both anchors while the overlay stays open. Closing spends the
return once and clears both anchors by commit. Reopening drops both anchors and the queued return
immediately, even under lock. Closing again before an unlocked publish cannot restore either opener.

Refreshing an open popup keeps its opening number. If the screen published it for A, then
`open_at` or `open_at_with_focus` changes it to B and it closes before the next unlocked
publish, the return still belongs to A. This includes a refresh during a lock followed by a
close on unlock. A close published while locked still drops the return under Rule 1.

Rule 3 compares the structural `top_modal` with `prev_modals` via `same_modal_instance`. A new top
discards every return. A surviving top at index `k` admits only closes above `k`. With no top,
consider the whole previous stack. Walk the admitted closes from top to bottom.
A dialog may close while a clipped header still hides it. Once it has left the stack,
try its published return after the stacked closes, only on a plain screen. A hidden
close cannot interrupt a visible modal.

A dialog or popup return binds on the first unlocked publish with a modal beneath the overlay.
Until then the return stays unbound, even if the window has published it on a plain screen.
Record every opening beneath the overlay at that point. For each modal in `prev_modals`, use
its last unlocked generation. The update that opens the overlay may also replace a covered
review. If `prev_order` places the stop in the previous top modal, only that opening qualifies.
If it has gone, no other modal can inherit the stop.

While a modal is on top, a return can land only in that exact opening. Skip unbound returns
and those whose record lacks the top opening. If no return qualifies, the top modal's own
entry policy applies. A named stop can still take focus through several closing overlays.
On a plain screen the stop needs no modal binding.

Only a close and reopen or a different stop starts a new binding. Compare the stops with
`same_widget`, so a live alias keeps the binding. So does naming the stop that an implicit
return already had. Replacing the hosted
menu through `menu_mut` or hiding an open dialog keeps it too. `Dialog::set_content` changes
the sheet's generation, so returns from above cannot skip the new review's heading by reusing
an approval id. The sheet's own return keeps its original binding.

Resolve each stop to a live id and require membership in `order`. For `OpenerOwned`, match
`opener_widget` against the raw id of either the stop owner or its publisher via `same_widget`.
A wrapper may declare its child's stop. An unrelated widget that happens to share the node id
cannot claim it. Skip rejected targets. Rule 5 considers a named `ExplicitClear` only on a plain
screen, after the search for a valid return. A valid return from a lower dialog therefore
wins over a higher popup's named clear.

- **Recovery after an interruption.** An eligible dialog or popup with no surviving focus
  uses its entry policy again after a cover, lock or hidden turn (Case 6b). The same applies
  when an initialized overlay regains stops after an empty order. This needs no change to
  the pending flag. A deliberate clear holds only in the same uninterrupted opening.
- **Withdrawn heading or vanished stop.** When dialog content gains a stop without
  `Dialog::set_content`, `offer_fallback_headings` drops the heading stop. Rule 6 Case 6b then
  focuses the entry stop with `modal_reset = true`. When a focused non-heading stop vanishes inside
  an unchanged `active_modal`, Rule 6 Case 6a picks the next surviving non-heading stop in
  `prev_order`. If none survives after `prev_focus`, Case 6a wraps to the first non-heading stop,
  else the offered heading, keeping `modal_reset = false`.
- **Empty order and background updates.** Rule 7 clears stale focus when no stop remains. A
  pending entry stays armed. A background update that preserves the focused stop and its active
  descendant emits no focus event or focus speech. If a table loses the active row key, the
  table keeps focus and publishes `ActiveDescendantChanged` for the replacement.

## Settlement

`MenuLayer` methods run without `&NodeIdMap`. `LayerState` stores `settled`, `turn_closed`, a FIFO
`transitions: Vec<PopupTransition>` (`Open { opener, restore, explicit }` or `Close`),
`published_modal`, `published_restore` and `open_gen`. Collapsing a submenu leaves the root open
and queues no return. A plain `Open` coalesces only with a trailing plain `Open` sharing the same
raw `opener`, preserving explicit opens and prior closes.
Synchronous `MenuLayer::close(&mut self) -> Option<NodeId>` previews the current raw stop.
It replays outstanding transitions using raw id equality. This preview may differ from the
published return, including after a refresh or when only the window can resolve an alias.

`walk_overlays` in `app_overlay.rs` settles every overlay with `&NodeIdMap` and pre-turn
`(focus, owner)`, descending into closed `DialogSheet::content` and hidden `Header::action`.
Hidden children stay out of ordinary drains and cannot claim a visible modal's id. If a closed
sheet or clipped action hides a previously published popup, dismiss the popup and collect its
return in Step 5. A popup prepared before its host first appears keeps waiting for entry.
Settlement runs before pre-layout drains, before `root.layout()` and after `root.layout()`.
`MenuLayer::sync_restore` calls `sync_menu_close()` first so `Escape`, `Tab`, item activation and
`A11yAction::Cancel` settle before Step 4.

FIFO replay drains `transitions`. An explicit `Open` sets `(opener, restore, named = true)`.
A plain `Open` checks `settled.or(turn_closed)` via `same_widget` to preserve
`(Some(op), prev_stop, prev_named)` across an unbroken chain, else resets to `(opener, restore,
named = false)`. Every `Open` consumes `turn_closed`. Switching from A to B and back to A
loses A's earlier stop. A plain opening without an opener also breaks the chain, even if the
prior opener returns during layout. `Close` moves `settled` into `turn_closed`. Ending open clears
`pending_close_restore` and learns `prev_focus` as `OpenerOwned` when `needs_initial_focus`,
`!named` and `same_widget(opener, owner)` hold. Ending closed arms
`pending_close_restore` from `published_restore`, which includes the published opening. Step 8
clears `turn_closed` and commits `published_modal` and `published_restore`.

## Publish

1. Reserve widget ids (`reserve_widget_ids`).
2. Settle overlays (`walk_overlays`) with pre-turn `(prev_focus, prev_owner)`. Layout runs only on
   layout-bearing paths (`initial_focus_and_snapshot`, `sync_tree`, `resize`, `set_theme`,
   `republish`, `perform_a11y` and events with `out.needs_layout`). `layout_tree` settles overlays
   before `root.layout()`, settles pointer capture and settles overlays again after
   `root.layout()`. On `perform_a11y`, events and `sync_tree` with a `TextField` `pending_refusal`
   (`app_screen.rs`, including `App::refuse_ime_edit`), settlement and pre-layout drain run before
   `layout_tree`.
3. Drain `(stack, slots)`-tagged `Explicit` candidates. `republish` skips widget effect and
   accessibility-event queues while keeping overlay settlement and focus drains. It includes
   any interrupted Tab in the normal priority order so secure input follows the recovered focus.
4. Reserve widget ids and run `build_raw_snapshot`, including sealing, modal isolation and
   `offer_fallback_headings` ([../modules/ofw-ui.md](../modules/ofw-ui.md)).
5. Collect `order`, `next_modals`, `top_modal`, `active_modal` (Rule 8) and `active_participating`.
   Drain the overlay `CloseRestore` entries in the same walk that identifies the openings.
   Drain even when locked so Rule 1 can discard a close in that publish.
6. Execute Rules 1 to 7 in strict order to compute `next_focus` and `modal_reset`.
7. [Reveal the focus target](#scroll-reveal) on an unlocked build. After each scroll rebuild,
   check the decision against the new tree.
8. Run `apply_focus_to_snapshot`. If published focus changed, call `root.root_focus_changed` so
   landmark focus memory (`F6`) stays current. Count a change in secure focus or a change of
   active modal on the same secure focus id, including entry from and return to a plain screen.
   Count coincident changes once, including a focus move or clear on unlock or lock.
   Collect `LiveSpeech`, diff and commit `next`. Record `prev_modals`, `prev_order` and open overlay
   anchors only when unlocked. Update `prev_modal` every time. Consume pending entry only on the
   same active opening with final focus or a deliberate clear. Clear closed anchors and
   `turn_closed`, sync capture and forget unheld retired secure ids.

## Scroll reveal

A focus move or an overlay entry starts a reveal. The first publish uses the same two passes as
later publishes. Each pass gets one layout and snapshot rebuild if it scrolled anything.

1. Find the focused stop's publisher along the build path. A wrapper can own its keys.
   A `Menu` reveals the active row in each open panel. It reduces the padding if the row
   barely fits. A `SideRail` reveals the active destination. A `Table` header reveals its
   active column horizontally and leaves the vertical offset alone. Body entry also keeps the
   vertical offset. If the user wheeled the active row away, the focus mark spans the body.
2. Use the new bounds to reveal the focused stop or active descendant in `ScrollPane` and
   `Dialog`. Work from the inside out. Apply each inner scroll displacement to its descendants
   when measuring the next container. The viewport and any hints outside it stay in place.
   A successful `ScrollTo` or `ScrollToRow` takes priority for this pass. Remember the keyboard
   target's new bounds so a quiet publish preserves the requested position.

A rail starts at its current destination. When text size or viewport height changes, a menu
or rail keeps a fully visible active item visible. If a wheel has moved the item out of view,
layout keeps the offset within the new scroll range. Focus entry reveals the item again.

In dialogs and panes, a focus move or overlay entry uses `Reveal::Force`. Tab, accessibility
focus, resize, theme change, root replacement and `republish` also force a reveal. They can
reveal the same stop without a new focus event or another composite entry. A wheel
without a focus move uses `Reveal::Hold`. Other updates use `Reveal::Track` for new targets
and reflow of a visible target.

While `keeps_live_capture` holds, track the bounds and leave both passes for later. A focus
move or entry sets `pending_post_capture_reveal`. The first publish after capture runs the
two passes once. A wheel, focus clear or lock cancels the pending reveal. An accessibility
scroll request lasts only for its own publish.

After each rebuild, `Resolution::recheck` collects the stack and order again. A lock clears
focus. Keep a winning decision only in the same top opening and check the target again,
including the owner or publisher of a learned return. If the opening changed or the target
failed, run the automatic rules on the new tree. Never replay explicit intents or traversal.
Only the final tree supplies the focus change count, events, history and published returns.

## Rules

Rules 1 to 7 run in strict top-to-bottom priority during Step 6, and the first match ends Step 6.
Rules 8 to 12 govern modal eligibility, scroll reveal, popup settlement and composite focus entry.
Accessibility diff events and macOS bridge notifications follow
[../modules/ofw-ui.md](../modules/ofw-ui.md) and [../modules/ofw-mac.md](../modules/ofw-mac.md).

| Rule | Case | Action | Findings |
| --- | --- | --- | --- |
| 1 | Window lock (`next.locked`) | Clear focus to `None`, drop intents from this locked publish, keep `needs_initial_focus` and `prev_modals`, clear `prev_modal` and `explicit_clear`, skip scroll | F2 |
| 2 | Explicit intent (`Explicit` / `TabMove`) | Walk authorized 4-tier candidates (`Direct`, `EventCallback`, `TabMove`, `WidgetPostLayout`), apply first valid stop or deliberate `None`, clear `needs_initial_focus` on `active_modal` | F1, F3 |
| 3 | Eligible `Node` or `OpenerOwned` restore | Walk closes above `top_modal` (none on a new top) top to bottom, verify the opening, live stop and `OpenerOwned` owner or publisher, focus first valid target and clear `needs_initial_focus` | F1, F3, F4 |
| 4 | Active modal `needs_initial_focus` | On a participating `active_modal`, focus its entry stop, clear `needs_initial_focus` and set `modal_reset = true`, or keep the flag and fall through when `order` is empty | F1, F2, F4 |
| 5 | Eligible `RestoreTarget::ExplicitClear` | When `top_modal.is_none()` and an eligible closing popup named `None`, clear focus to `None` | F1, F3, F4 |
| 6 | Active modal focus continuity | When participating `active_modal == Some(m)` has nonempty `order`, current focus left `order` and `(!explicit_clear or prev_modal != Some(m))`, apply Case 6a or Case 6b | F4, F7 |
| 7 | Reconcile | Keep current focus when inside `order`, else clear focus to `None` | F1, F3 |
| 8 | Active-modal eligibility | Require unlocked snapshot, top `States::MODAL` and neither `DISABLED` nor `INACCESSIBLE`, limiting Rules 4 and 6 to participating overlays while keeping isolation universal | F2, F4 |
| 9 | Dialog and pane scroll reveal | Set `modal_reset = true` only from Rule 4 or Rule 6 Case 6b on `active_modal`, keep `ScrollPane` and `scroll_target` reveals and defer reveal under live pointer capture | F2 |
| 10 | Popup settlement timing | Sync `Menu.close_requested` first in `sync_restore`, settle before drains, before layout and after layout across closed dialogs and hidden header actions, drop focus writes from `MenuLayer::layout` | F5 |
| 11 | Popup opener continuity | Replay `LayerState` transitions FIFO with `&NodeIdMap`, keep `turn_closed` until Step 8, anchor restores to `published_restore` and require an unbroken `same_widget` chain | F6 |
| 12 | Composite focus entry | Reveal active menu items, rail destinations and table header columns. Keep the table body's vertical offset. Rebuild changed geometry before revealing outer containers. | F8 |

## Tests

In `wallet/crates/ofw-ui`, four integration test binaries share `tests/focus_support/mod.rs`.
The unit tests live in `src/app_focus_tests.rs`.
The tests check `app.focus()`, `app.a11y_snapshot().focus`, exact `A11yEvent` sequences and
`A11ySnapshot::validate()`.

- **`tests/focus_rules_entry.rs` (Rules 1 to 4, F1, F3).** This suite tests lock recovery with and
  without `release_destroyed_a11y`, 4-tier `Explicit` order, queued `TabMove` and Decision 47 drain
  authorization. It also tests stacked and aliased `CloseRestore`, `menu_mut` replacement, reopened
  reviews and covered `needs_initial_focus` retention.
- **`tests/focus_rules_restore.rs` (Rules 5 to 8, F7).** This suite tests `ExplicitClear` on plain
  screens versus modals, Case 6a next-stop recovery and Case 6b empty-order and withdrawn-heading
  recovery. It also tests `explicit_clear` hover silence, silent background updates, custom
  `States::MODAL` hosts and `DISABLED`/`INACCESSIBLE` modal eligibility.
- **`tests/focus_rules_popup.rs` (Rules 3, 10 and 11).** This suite tests `Escape`, `Tab`, `Cancel`,
  outside click, command activation, `close()` and nested dialog-and-popup closes. It also tests
  `A`/`B`/`A` replay, unpublished close anchoring and `OpenerOwned` impostor rejection.
  It checks returns through sibling popups, hidden dialogs and replaced reviews.
- **`tests/focus_rules_scroll.rs` (Rules 9 and 12, F2, F8).** This suite tests covered-dialog wheel
  preservation, deferred post-capture reveal, `ScrollPane` and `scroll_target` compatibility,
  nested panes, composite bounds after scrolling, horizontal header entry and rail wheel retention.
  It also checks a new modal, lock or change of return owner during a rebuild.
- **Updated regressions.** `tests/dialog_behind_modal.rs` asserts uncovered heading focus (F2, F4).
  `tests/focus_rules_popup.rs` and its fixtures cover header-action layout settlement (F5)
  and opener switches (F6). `tests/menu_named_restore.rs` keeps the named-stop regressions.

## Plan

Each step is one test-first commit passing `wallet/check.sh` while keeping every touched Rust file
within 300 lines and every function within 30 lines
([../../CONTRIBUTING.md](../../CONTRIBUTING.md)).

| Step | Change | Files |
| --- | --- | --- |
| 1 | Share `is_active_modal`, guard `DialogSheet::resolve_initial_focus` and stop covered dialogs from forcing scroll (F2) | `wallet/crates/ofw-ui/src/focus.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/heading.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/sheet_nav.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/scroll.rs`, `wallet/crates/ofw-ui/tests/dialog_behind_modal.rs`, `wallet/crates/ofw-ui/tests/focus_support/mod.rs`, `wallet/crates/ofw-ui/tests/focus_rules_scroll.rs` |
| 2 | Add `FocusHistory`, `ModalInstance`, typed intents (4-tier `Explicit`, queued `TabMove`, Decision 47 authorization, `CloseRestore`) and Rules 1 to 8 in `app_focus.rs` (F1, F3, F4) | `wallet/crates/ofw-ui/src/app_focus.rs`, `wallet/crates/ofw-ui/src/app_focus_tests.rs`, `wallet/crates/ofw-ui/src/app_overlay.rs`, `wallet/crates/ofw-ui/src/app.rs`, `wallet/crates/ofw-ui/src/app_publish.rs`, `wallet/crates/ofw-ui/src/app_queues.rs`, `wallet/crates/ofw-ui/src/app_state.rs`, `wallet/crates/ofw-ui/src/app_wipe.rs`, `wallet/crates/ofw-ui/src/app_keyboard.rs`, `wallet/crates/ofw-ui/src/event_cx.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/sheet.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/sheet_nav.rs`, `wallet/crates/ofw-ui/src/widgets/menu/layer.rs`, `wallet/crates/ofw-ui/src/widgets/menu/layer_state.rs`, `wallet/crates/ofw-ui/tests/dialog_behind_modal.rs`, `wallet/crates/ofw-ui/tests/focus_rules_entry.rs` |
| 3 | Move `MenuLayer` initial focus to Rule 4, delete `Menu::set_pending_focus`, sync `Menu.close_requested` first in `sync_restore` and settle across closed dialogs and hidden header actions (F5) | `wallet/crates/ofw-ui/src/app_overlay.rs`, `wallet/crates/ofw-ui/src/app_focus.rs`, `wallet/crates/ofw-ui/src/app_publish.rs`, `wallet/crates/ofw-ui/src/widgets/header.rs`, `wallet/crates/ofw-ui/src/widgets/dialog.rs`, `wallet/crates/ofw-ui/src/widgets/menu.rs`, `wallet/crates/ofw-ui/src/widgets/menu/layer.rs`, `wallet/crates/ofw-ui/src/widgets/menu/layer_state.rs`, `wallet/crates/ofw-ui/tests/focus_rules_popup.rs` |
| 4 | Replace single-slot `Held` in `LayerState` with FIFO `PopupTransition` replay, `turn_closed`, `published_restore` anchoring and `OpenerOwned` owner or publisher verification (F6) | `wallet/crates/ofw-ui/src/widgets/menu/layer_state.rs`, `wallet/crates/ofw-ui/src/widgets/menu/layer_settle.rs`, `wallet/crates/ofw-ui/src/widgets/menu/layer.rs`, `wallet/crates/ofw-ui/src/app_focus.rs`, `wallet/crates/ofw-ui/tests/focus_rules_popup.rs` |
| 5 | Complete Rule 6 Cases 6a and 6b, Rule 5 plain-screen gate and custom modal host isolation (F7) | `wallet/crates/ofw-ui/src/app_focus.rs`, `wallet/crates/ofw-ui/src/app_focus_tests.rs`, `wallet/crates/ofw-ui/src/app_publish.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/sheet_nav.rs`, `wallet/crates/ofw-ui/tests/focus_rules_restore.rs` |
| 6 | Add Rule 12 composite focus-entry reveal with post-scroll rebuild in `app_publish/scroll.rs`, `SideRail::layout` wheel preservation, `Table` body-only trigger, deferred post-capture reveal and module doc update (F8) | `wallet/crates/ofw-ui/src/app_publish/scroll.rs`, `wallet/crates/ofw-ui/src/app_publish.rs`, `wallet/crates/ofw-ui/src/app_capture.rs`, `wallet/crates/ofw-ui/src/widgets/menu.rs`, `wallet/crates/ofw-ui/src/widgets/menu/paint.rs`, `wallet/crates/ofw-ui/src/widgets/side_rail.rs`, `wallet/crates/ofw-ui/src/widgets/side_rail/paint.rs`, `wallet/crates/ofw-ui/src/widgets/table.rs`, `wallet/crates/ofw-ui/src/widgets/table/scroll.rs`, `wallet/crates/ofw-ui/tests/focus_rules_scroll.rs`, `doc/modules/ofw-ui.md` |
