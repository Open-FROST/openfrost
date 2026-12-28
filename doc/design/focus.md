# Focus

`ofw-ui` resolves keyboard focus once per publish. The window checks focus against the
same tree that it exposes to accessibility. A scroll can change that tree before commit.

See the [module page](../modules/ofw-ui.md#focus), [accessibility design](wallet-accessibility.md)
and decisions [47](../decisions.md#47-the-toolkit-places-every-widget-and-routes-input-by-publisher),
[50](../decisions.md#50-focus-moves-by-one-ordered-rule-set) and
[58](../decisions.md#58-the-top-modal-bounds-traversal-and-return-focus).

## Ownership

`App` owns keyboard focus through `FocusManager` and one `FocusHistory` struct in `app_focus.rs`,
initialized by `initial_focus_and_snapshot`. Widgets never mutate `FocusManager` directly.
They queue requests, mark initial focus pending or append popup transitions.

`ModalInstance { id: NodeId, gen: u64 }` identifies one continuous modal opening. `DialogSheet`
takes a fresh, process-wide opening number on each closed-to-open transition and on
`Dialog::set_content` while open. `MenuLayer` takes one on every closed-to-open transition. A
reconstructed dialog can reuse all of the old ids, so a per-widget counter would collide.
Custom `States::MODAL` hosts use `gen = 0`. The `same_modal_instance` check requires equal
generations and `same_widget(a.id, b.id, id_map)`.

- **`prev_modals: Vec<ModalInstance>`.** This vector stores bottom-to-top `States::MODAL` instances
  from the last unlocked publish. Like `clean_records`, it survives a lock so an overlay
  closing on unlock can restore its opener. A close during a locked publish loses its return
  under Rule 1. Unlock never replays that close.
- **`prev_modal: Option<ModalInstance>`.** This field stores the eligible active modal from
  the last commit. A lock, plain screen or ineligible top modal clears it.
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
  capture. A wheel, focus clear or lock cancels it.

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

`App` collects typed intents. The public method
`Widget::take_focus_request(&mut self) -> Option<Option<NodeId>>` feeds tiers 2 and 4.
An outer `None` leaves focus alone. An inner `None` asks to clear it.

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
     `TabMove { backwards }` on `EventOutcome`. A popup handles `Tab` by closing. Rule 2 steps
     from the focused stop in the new order. If it vanished, scan `prev_order` in the requested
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
  `Explicit(None)` clears focus. A target must resolve through `id_map.resolve_live` to a stop in
  the new order. Rejected requests and empty traversals fall through. Only the final commit
  consumes pending entry and records a deliberate clear in an active modal.
- **Close restore (`CloseRestore`).** A separate internal walk drains the published opening,
  its `RestoreTarget` and the openings that may accept the return.
  `DialogSheet::cancel_in_event` and `cancel_from_a11y` arm `pending_close_restore`.
  An explicit focus request from `on_cancel` therefore beats restoration.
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

`Overlays::collect` records the active overlay's entry stop separately from its pending flag.
A heading-first dialog prefers its heading when offered. Otherwise the dialog takes the first
non-heading stop in the sheet, then the offered heading. A popup takes the menu's stop.

Rule 4 requires pending entry and an available stop. It sets `modal_reset` to force a reveal.
A covered, hidden or locked overlay keeps its pending flag. So does an overlay with an empty
order unless the user deliberately cleared focus. Rule 6 can use the same entry policy after
an interruption even if Rule 4 already ran in a previous publish. Commit consumes pending
entry only on the final active opening with focus or a deliberate clear.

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

A close and reopen or a different stop starts a new binding. Compare the stops with
`same_widget`, so a live alias keeps the binding. Naming a previously implicit stop or changing
the opener while naming the same stop also keeps the binding. So does replacing the hosted
menu through `menu_mut` or hiding an open dialog. `Dialog::set_content` changes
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
  when an initialized overlay regains stops after an empty order. A deliberate clear holds
  only in the same uninterrupted opening.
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

A `MenuLayer` can open or close without access to the window's `NodeIdMap`. Its `LayerState`
holds a queue of `PopupTransition` values. A `Replay` remembers the settled return and the
one closed earlier in the same turn (`turn_closed`). The shared `OverlayState` tracks the
opening number, published opening and return, and any pending close. Collapsing a submenu
leaves the root open. A plain open coalesces only with a trailing plain open for the same raw
opener. Explicit opens and closes keep their places in the queue.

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

Replay walks the queue in order. An explicit open names its return, including `None`.
A plain open inherits the settled or just-closed return only if both openers exist and
`same_widget` matches them. Each open consumes `turn_closed`. Switching from A to B and back
to A loses A's earlier stop. Opening without an opener also breaks the chain. A close moves
the settled return to `turn_closed`.

A pending popup with an unnamed return learns the previous focus stop when its opener owns
that stop. A popup that ends closed takes its return from `published_restore`. Commit clears
`turn_closed` and records the opening and return for each published overlay.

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
   [fallback headings](../modules/ofw-ui.md#focus).
5. Collect the focus order, modal stack, eligible top (Rule 8) and any participating entry stop.
   Drain the overlay `CloseRestore` entries in the same walk that identifies the openings.
   Drain even when locked so Rule 1 can discard a close in that publish.
6. Run Rules 1 to 7 in order to choose focus and decide whether entry forces a reveal.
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
   active column horizontally and leaves the vertical offset alone. Entering the table
   body reveals the active row vertically. When the offset changes, the rebuild publishes
   the visible rows and cells before the enclosing panes measure the target.
2. Use the new bounds to reveal the focused stop or active descendant in `ScrollPane` and
   `Dialog`. Work from the inside out. Apply each inner scroll displacement to its descendants
   when measuring the next container. The viewport and any hints outside it stay in place.
   A successful `ScrollTo` or `ScrollToRow` takes priority for this pass. Remember the keyboard
   target's new bounds so a quiet publish preserves the requested position.

A rail starts at its current destination. When text size or viewport height changes, a menu
or rail keeps a fully visible active item visible. If a wheel has moved the item out of view,
layout keeps the offset within the new scroll range. Focus entry reveals the item again.

A table follows a visible active row through a sort or model refresh. If a wheel has already
moved that row offscreen, the table keeps the wheel position within the new range.
The full-body focus mark appears when the user wheels the active row out of view while
the body holds focus. Clicking a fully visible row selects it in place.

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

The first applicable rule from 1 to 7 wins in [publish step 6](#publish).
Rules 8 to 12 govern modal eligibility, scroll reveal, popup settlement and composite entry.
Accessibility diff events and macOS bridge notifications follow
[../modules/ofw-ui.md](../modules/ofw-ui.md) and [../modules/ofw-mac.md](../modules/ofw-mac.md).

| Rule | Case | Action |
| --- | --- | --- |
| 1 | Window lock | Clear focus, drop this turn's intents and skip reveal. Keep pending entry and the last unlocked stack. |
| 2 | Explicit intent or traversal | Take the first valid stop or deliberate clear in the [four tiers](#intents). |
| 3 | Eligible return | Try published returns in [stack order](#return-focus-and-missing-targets). Check the opening, live stop and any required owner or publisher. |
| 4 | Pending entry | Choose the active dialog or popup's entry stop if one exists. Force a reveal. |
| 5 | Named popup clear | Clear focus only on a plain screen. |
| 6 | Lost focus in an active dialog or popup | Respect a deliberate clear in the same opening. For a lost control, try its successor, first control or heading (6a). For a withdrawn heading or interrupted opening, use entry and force a reveal (6b). |
| 7 | Reconcile | Keep focus if the stop is still in the order. Otherwise clear it. |
| 8 | Modal eligibility | Only the enabled, accessible top modal of an unlocked window can be active. Isolation covers every modal. Only dialogs and popups get automatic entry and recovery. |
| 9 | Dialog and pane scrolling | Reveal from the inside out. Honor accessibility scroll targets and defer focus reveal during live capture. |
| 10 | Popup settlement | Check menu dismissal first. Settle before drains and on both sides of layout, including hidden actions and closed dialogs. |
| 11 | Opener continuity | Replay transitions in order with the window's id map. Preserve returns along an unbroken opener chain. Close against the published return. |
| 12 | Composite entry | Reveal the active menu item, rail destination, table header column or body row. Rebuild changed geometry before revealing outer containers. |

## Tests

In `wallet/crates/ofw-ui`, four integration test binaries share `tests/focus_support/mod.rs`.
The unit tests live in `src/app_focus_tests.rs`.
The tests check `app.focus()`, `app.a11y_snapshot().focus`, exact `A11yEvent` sequences and
`A11ySnapshot::validate()`.

- **`tests/focus_rules_entry.rs` (Rules 1 to 4).** This suite tests lock recovery with and
  without `release_destroyed_a11y`, 4-tier `Explicit` order, queued `TabMove` and Decision 47 drain
  authorization. It also tests stacked and aliased `CloseRestore`, `menu_mut` replacement, reopened
  reviews and covered `needs_initial_focus` retention.
- **`tests/focus_rules_restore.rs` (Rules 5 to 8).** This suite tests `ExplicitClear` on plain
  screens versus modals, Case 6a next-stop recovery and Case 6b empty-order and withdrawn-heading
  recovery. It checks clears across hover, background updates, custom hosts and disabled or
  inaccessible modals. It also covers a clipped header, a lifted cover and a replaced review.
- **`tests/focus_rules_popup.rs` (Rules 3, 10 and 11).** This suite tests `Escape`, `Tab`, `Cancel`,
  outside click, command activation, `close()` and nested dialog-and-popup closes. It also tests
  `A`/`B`/`A` replay, unpublished close anchoring and `OpenerOwned` impostor rejection.
  It checks returns through sibling popups, hidden dialogs and replaced reviews.
- **`tests/focus_rules_scroll.rs` (Rules 9 and 12).** This suite tests covered-dialog wheel
  preservation, deferred post-capture reveal, `ScrollPane` and `scroll_target` compatibility,
  nested panes, composite bounds after scrolling and rail wheel retention. It checks horizontal
  header entry, vertical body entry, virtual cells, sorting and model refreshes. It also checks
  a new modal, lock or change of return owner during a rebuild.
- `tests/dialog_behind_modal.rs` checks uncovered heading focus. `tests/menu_named_restore.rs`
  checks named returns. `tests/table_focus.rs` checks the full-body border after a wheel scroll
  moves the active row out of view while the body holds focus.
