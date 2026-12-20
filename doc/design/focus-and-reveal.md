# Focus and reveal

This note specifies keyboard focus management and the truncated-name reveal view for `ofw-ui`. It
builds on [../modules/ofw-ui.md](../modules/ofw-ui.md),
[wallet-accessibility.md](wallet-accessibility.md),
[decision 47](../decisions.md#47-the-toolkit-places-every-widget-and-routes-input-by-publisher) and
[decision 50](../decisions.md#50-focus-moves-by-one-ordered-rule-set). It also builds on the
`wallet-p1-ui-text` branch, which routed chrome labels through `access_escape`, added
`LayoutCx::is_dialog_content`, added `fonts::measure_cells` and moved `Show QR` names to slot-only
wording.

The chrome review of PR #56 found eight focus defects across dialogs, popup menus, fallback
headings and scrolled composites. Truncated accessible names also end with
` [label truncated, full sanitized label available]`, while no view displays that full sanitized
label. This design replaces the ad-hoc focus paths with one ordered rule set and defines the
read-only reveal dialog and its build plan.

## Findings

Eight focus findings from the PR #56 chrome review drive the ordered rule set.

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
  focus to `None`. When a dialog's focused stop leaves the order (disabled, removed or sealed),
  `reconcile` also clears focus to `None` instead of moving focus inside the dialog.
- **F8.** Pressing `Tab` into a wheel-scrolled standalone `Menu`, `SideRail` or `Table` can leave
  the active item or row scrolled out of view. Fixing this requires a composite focus-entry reveal
  hook that preserves wheel scroll while focus stays inside the composite.

## Focus

### Ownership

`App` owns keyboard focus through `FocusManager` (`current: Option<NodeId>` and `changes: u64`) and
one compact `FocusHistory` struct in `app_focus.rs`. Widgets never mutate `FocusManager` directly.
Widgets queue typed focus intents, mark modal initial focus pending, or append popup transitions.
`App` resolves focus once per publish through one ordered rule set.

`ModalInstance { id: NodeId, gen: u64 }` identifies one continuous opening of a modal node. Built-in
overlays (`DialogSheet` and `MenuLayer`) increment a monotonic `open_gen: u64` on every
closed-to-open transition and on `Dialog::set_content` while open. Custom `States::MODAL` hosts use
`gen = 0`. Two instances match under `same_modal_instance(a, b, id_map)` when `a.gen == b.gen` and
`same_widget(a.id, b.id, id_map)` holds.

`FocusHistory` stores five fields across publishes.

- **`prev_modals: Vec<ModalInstance>`.** This vector stores the bottom-to-top `States::MODAL`
  instances published in the previous unlocked snapshot. Step 8 updates `prev_modals` only when
  `!next.locked`, matching `App::clean_records`. Preserving `prev_modals` across a lock lets an
  overlay closing on the unlock update restore its opener.
- **`prev_modal: Option<ModalInstance>`.** This field stores the eligible active modal from Step 5
  of the immediately preceding publish, after Rule 8. Step 8 updates `prev_modal` on every publish.
  `prev_modal` becomes `None` after a lock, a plain screen, or a disabled or inaccessible top modal.
- **`prev_order: Vec<NodeId>`.** This vector stores the focus order from Step 5 of the previous
  unlocked publish. Rule 6 and `Tab` traversal read `prev_order` when the previously focused stop
  vanished from `order`.
- **`explicit_clear: bool`.** This flag is true only while Rule 2's deliberate `Explicit(None)`
  holds inside an unchanged active modal. Focus becoming `Some`, a modal change, a window lock, or
  leaving modal scope resets `explicit_clear` to `false`.
- **`pending_post_capture_reveal: bool`.** This flag is true when live pointer capture deferred a
  focus reveal in Step 7. Ending or cancelling capture replays that reveal unless a wheel scroll
  intervened or focus cleared.

`App::with_id_map` initializes `FocusHistory` from the initial snapshot through one helper, keeping
`App::with_id_map` within the 30-line function limit.

### Stack

Every open `DialogSheet` (`Role::Dialog` or `Role::AlertDialog`) and every open popup `Menu`
(`Role::Menu`) publishes `States::MODAL`. In an unlocked snapshot, the `States::MODAL` nodes in
`snapshot.nodes` define the modal stack from bottom to top. `Dialog` and `MenuLayer` build
`background` before their overlay child, and `DialogSheet` builds its modal node before `content`.
Outer and lower modals therefore always precede inner and upper modals.

The **active modal** is the last `States::MODAL` node in `snapshot.nodes`, matching
`focus::modal_scope_of`, when that node passes eligibility. An open modal is **covered or
ineligible** when any of these four conditions hold.

- The published snapshot is locked (`snapshot.locked` is true).
- Its live modal node is absent from `snapshot.nodes`.
- Its live modal node sits outside `modal_scope(snapshot)`.
- Its live modal node carries `States::DISABLED` or `States::INACCESSIBLE`.

One shared helper (`focus::is_active_modal`) checks whether a modal node is the eligible active
modal. Fallback heading offers, modal initial focus, modal focus continuity and dialog scroll resets
all read that helper.

Modal isolation (`apply_modal_isolation`, `modal_scope`, `reach_of` and `check_a11y_gate`) remains
universal for every `States::MODAL` node, including custom modal hosts. Automatic initial focus
(Rule 4) and active-modal continuity recovery (Rule 6) apply only to **participating overlays**
(`DialogSheet` and `MenuLayer`). A custom `States::MODAL` host manages its own child focus through
explicit requests and `App::set_focus`. Custom hosts still block background input and cover lower
overlays, preserving `tests/modal_hosts.rs`.

### Intents

`ofw-ui` replaces the untyped `Option<Option<NodeId>>` primary and fallback pair with distinct
focus intent kinds.

- **Explicit (`Explicit(Option<NodeId>)` and `TabMove { backwards: bool }`).** Direct user, API,
  accessibility-action, keyboard-traversal and callback requests produce explicit candidates. Rule 2
  evaluates authorized candidates in one strict 4-tier total order.
  1. **Direct.** `App::set_focus(target)` forwards `Explicit(resolved)` into `publish` when focus
     changes. `A11yAction::Focus` preserves `resolve_a11y_focus_target` rejection and
     child-to-container `active_descendant` resolution in `app_a11y_gate.rs`.
  2. **Event and action callbacks.** `EventCx::request_focus` calls from dispatch run in reverse
     call order (last call first). Authorized pre-layout `Widget::take_focus_request` values follow
     in reverse preorder.
  3. **Tab traversal.** Unhandled `Tab` and `Shift+Tab` (without `ctrl`, `alt` or `cmd`) queue
     `TabMove { backwards }` on `EventOutcome`. `app_keyboard.rs` no longer calls
     `FocusManager::advance` during dispatch, preserving popup `Tab` dismissal in
     `widgets/menu/nav.rs`. Rule 2 computes the next stop against Step 5's final `order` from
     `prev_focus`, wrapping modulo `order.len()`. When `prev_focus` left `order`, `TabMove` steps
     from `prev_focus`'s slot in `prev_order` to the next or previous surviving stop in `order`
     before wrapping. `App::handle_event` returns `Handled::Yes` when `TabMove` moved focus or when
     `active_modal.is_some()` (single-stop modal trapping), and `Handled::No` otherwise.
  4. **Post-layout widget requests.** Authorized `Widget::take_focus_request` values drained after
     layout run in reverse preorder (last in tree order first).

  Every `Widget::take_focus_request` drain tags each value with the emitter's `(stack, slots)` path
  to uphold Decision 47 isolation. Rule 2 authorizes a widget request when the emitter completed
  its build in `next` (`records.placed`) and sits inside `active_modal`'s scope. Pre-layout drains
  on event and `perform_a11y` turns also authorize emitters completed inside the pre-turn modal
  scope. Unbuilt widgets below a caught build panic and background widgets behind an open modal drop
  their requests before Rule 2.

  Rule 2 walks the 4-tier candidate list from first to last. `Explicit(None)` is a deliberate clear,
  succeeds at once, sets `explicit_clear = active_modal.is_some()`, clears `needs_initial_focus` on
  `active_modal` and ends Step 6. `Explicit(Some(raw))` resolves `live = id_map.resolve_live(raw)`
  and succeeds when `order.contains(&live)`, clearing `explicit_clear` and `needs_initial_focus` on
  `active_modal`. A rejected `Explicit(Some(raw))` leaves `needs_initial_focus` and `explicit_clear`
  untouched and continues to the next candidate. When `TabMove` finds a nonempty `order`, `TabMove`
  applies the computed stop and clears `needs_initial_focus` and `explicit_clear`. When `TabMove`
  finds an empty `order`, `TabMove` leaves `needs_initial_focus` intact and does not set
  `explicit_clear`. If every explicit candidate fails, Rule 2 falls through to Rule 3.
- **Close restore (`CloseRestore { modal: ModalInstance, target: RestoreTarget }`).** Overlay close
  paths emit close-restore entries through a crate-internal drain separate from
  `Widget::take_focus_request`. `DialogSheet::cancel_in_event` and `DialogSheet::cancel_from_a11y`
  write `pending_close_restore` instead of calling `EventCx::request_focus` or overwriting
  `pending_focus`, so an `on_cancel` handler calling `cx.request_focus` emits `Explicit` and beats
  restoration.
  - `RestoreTarget::Node(NodeId)` returns focus to a remembered dialog opener or an explicitly
    named popup stop from `MenuLayer::open_at_with_focus(..., Some(stop))`.
  - `RestoreTarget::OpenerOwned { opener_widget: NodeId, stop: NodeId }` returns focus for plain
    `MenuLayer::open_at` implicit and learned stops, requiring widget-owner verification in Rule 3.
  - `RestoreTarget::ExplicitClear` clears focus only on a plain screen when
    `MenuLayer::open_at_with_focus(..., None)` explicitly named `None`.
- **No intent.** Closing a `Dialog` opened with `open_from(None)` or a `MenuLayer` opened with
  plain `open_at(..., None)` emits no `CloseRestore`.

Public `Widget::take_focus_request(&mut self) -> Option<Option<NodeId>>` keeps its signature for
buttons, check boxes, rails, menu command callbacks and custom widgets, and feeds Tiers 2 and 4.

### Initial focus

`DialogSheet` and `MenuLayer` both resolve initial focus in the same post-build Rule 4 step.
`MenuLayer::layout` computes only panel geometry and never clears `needs_initial_focus` or writes
`Menu::pending_focus`. Step 3 deletes the private `Menu::set_pending_focus` setter alongside its
call site.

`DialogSheet` increments `open_gen` and sets `needs_initial_focus = true` when opening from closed
in `open_from` and on `Dialog::set_content` while open. `MenuLayer` increments `open_gen` on every
closed-to-open transition, including a same-turn close followed by open. `MenuLayer` sets
`needs_initial_focus = true` on `open_at`, on `open_at_with_focus` and when `track_menu` observes a
replaced `Menu` id. Reopening either overlay in the turn that closed the overlay clears
`pending_close_restore` and arms `needs_initial_focus = true`.

Only a participating active modal evaluates `needs_initial_focus`. Covered modals and modals under a
window lock preserve `needs_initial_focus = true` and emit no scroll reset. When Rule 4 evaluates
`active_modal`, Rule 4 computes its entry stop from `order`.

- A `DialogSheet` chooses `live_heading` when `focus_heading_first` is true and `live_heading` sits
  in `order`. Otherwise `DialogSheet` chooses the first stop in `order` under `live_sheet` other
  than `live_heading`. When no content stop sits in `order`, `DialogSheet` chooses `live_heading`
  if the fallback heading offer placed `live_heading` in `order`.
- A `MenuLayer` chooses `live_menu_id` when `live_menu_id` sits in `order`.

Rule 4 clears `needs_initial_focus = false`, lands focus and sets `modal_reset = true` only when an
entry stop exists in `order`. When `order` has no entry stop, such as a sealed dialog with zero
controls, Rule 4 keeps `needs_initial_focus = true` and `modal_reset = false`. Rule 4 then falls
through to Rule 7. As soon as a stop appears on a later publish, Rule 4 lands initial focus.

When an `Explicit` intent or a valid Rule 3 restore lands focus, `App` clears
`needs_initial_focus = false` on `active_modal`. A later publish then keeps the landed focus.

### Return focus

Each participating overlay snapshots `published_modal: Option<ModalInstance>` and
`published_restore: Option<RestoreTarget>` during Step 8 whenever the overlay commits open in
`next_modals`, and clears both when committed closed. An overlay emits a `CloseRestore` only when
`published_modal` was `Some` in the last unlocked snapshot and the overlay ends settlement closed.

Anchoring `CloseRestore` to `(published_modal, published_restore)` guarantees three properties.

- **Aliased and replaced modal ids.** When a retained overlay reopens before
  `release_destroyed_a11y`, `NodeIdMap::resolve_for_build` assigns a fresh live id `L1`. Replacing a
  hosted popup via `menu_mut` also changes raw `menu.id()`. Tagging `CloseRestore.modal` with the
  committed `published_modal` matches `prev_modals` across aliases, locks and `menu_mut`
  replacements.
- **No hijack by unpublished transitions.** Switching an open overlay from opener `A` to `B` and
  closing in the same update never published `B`. Because `CloseRestore` emits `published_restore`,
  closing restores `A` instead of unpublished `B`. An overlay opened and closed in one turn has
  `published_modal == None` and emits no `CloseRestore`.
- **Reopened review safety.** Closing a popup and closing and reopening a review dialog `D` in one
  update increments `D`'s `open_gen`. `D`'s new `ModalInstance` no longer matches `prev_modals`, so
  Rule 3 discards the popup's stale return stop and Rule 4 lands focus on `D`'s review heading.

`App` filters `CloseRestore` entries against `prev_modals` and `active_modal` using
`same_modal_instance`.

- When `active_modal` is `Some(new_top)` and `new_top` matches no entry in `prev_modals`, `new_top`
  is a newly opened or reopened modal. `App` discards every `CloseRestore` so the new opening starts
  on its initial focus.
- When `active_modal` is `Some(top)` matching `prev_modals[k]`, every modal in `prev_modals[..=k]`
  was covered beneath `top` or is `top` itself. `App` discards `CloseRestore` entries matching
  `prev_modals[..=k]` or absent from `prev_modals`. Only overlays matching `prev_modals[(k + 1)..]`
  are eligible, tried top to bottom.
- When `active_modal` is `None`, every closing overlay matching `prev_modals` is eligible, tried top
  to bottom.

For each eligible entry top to bottom, Rule 3 validates the target.

- `RestoreTarget::Node(id)` resolves `live = id_map.resolve_live(id)` and applies when
  `order.contains(&live)`.
- `RestoreTarget::OpenerOwned { opener_widget, stop }` resolves `live = id_map.resolve_live(stop)`
  and applies only when `order.contains(&live)` and `build.records.owner(live)` names a widget whose
  raw id satisfies `same_widget(record.raw, opener_widget, id_map)`. An impostor widget whose raw id
  equals another widget's published node never focuses that other publisher's control.
- When a target fails validation, Rule 3 rejects that entry and continues down the closing stack.
- `RestoreTarget::ExplicitClear` applies only in Rule 5 when `active_modal.is_none()`, so closing a
  named-clear popup never clears focus inside a newly opened, covered pending or already-entered
  modal.

### Popup settlement

`MenuLayer::open_at`, `open_at_with_focus` and `close` run without `&NodeIdMap`. `LayerState` stores
the last settled state (`settled: Option<SettledStop>`), the pre-close state for this publish
(`turn_closed: Option<SettledStop>`) and a FIFO vector `transitions: Vec<PopupTransition>`.
`LayerState` also tracks `published_modal`, `published_restore` and `open_gen`. Each transition is
either `Open { opener: Option<NodeId>, restore: Option<NodeId>, explicit: bool }` or `Close`.

Pushing a plain `Open` coalesces with a trailing plain `Open` only when both entries have
`explicit == false` and equal raw `opener` ids. Pushing a plain `Open` never overwrites a trailing
explicit `Open`, preserving `open_at_with_focus(A, B)` followed by plain `open_at(A)`. Pushing any
`Open` leaves any prior `Close` intact so `open_gen` advances cleanly on close-then-reopen.

Synchronous `MenuLayer::close(&mut self) -> Option<NodeId>` runs without `&NodeIdMap` and returns a
raw-id preview of the return stop. That preview reads `published_restore` when open and published,
else replays unsettled transitions with raw equality, returning `None` when closed or named `None`.
Authoritative close restoration still runs during settlement with `&NodeIdMap`.

`App` settles every overlay through `walk_overlays` in `app_overlay.rs` with `&NodeIdMap` and the
pre-turn `(focus, owner)`. `walk_overlays` traverses closed `DialogSheet::content` and hidden
`Header::action` alongside visible children. Closing a dialog or hiding a header action therefore
never strands a nested popup restore or leaves stale transitions behind.

Settlement runs at three points in a publish.

1. Before draining queues on events and accessibility actions, settling same-event open and close
   sequences before producing `CloseRestore`.
2. Before `root.layout()` in `initial_focus_and_snapshot` and `layout_tree`.
3. After `root.layout()` in `initial_focus_and_snapshot` and `layout_tree`, settling popups that
   layout revealed inside containers such as `Header::with_action` or `SignerTile`.

At the start of `MenuLayer::sync_restore`, the layer calls `self.sync_menu_close()` before replaying
`transitions`. Keyboard `Escape`, `Tab`, item activation and `A11yAction::Cancel` or `Press` set
`Menu.close_requested = true`. Syncing before replay appends `PopupTransition::Close` and settles
the close before Step 4 builds the snapshot.

Settlement replays `transitions` in FIFO order and drains `transitions`.

- On `Open { opener, restore, explicit }` with `explicit == true`, current state becomes
  `(opener, restore, named = true)` and `turn_closed` clears.
- On a plain `Open` (`explicit == false`), settlement checks the preceding state
  (`settled.or(turn_closed)`) for opener continuity via `same_widget`. On a match, state keeps
  `(Some(op), prev_stop, prev_named)` and `turn_closed` clears. Otherwise continuity breaks and
  state becomes `(opener, restore, named = false)`. Preserving `turn_closed` until Step 8 keeps
  named and learned stops intact when layout reopens a popup after pre-layout settlement ran
  `close()`.
- On `Close`, settlement moves `settled` into `turn_closed` and sets `settled = None`.
- After replay, if the popup ends open (`self.st.open`), `pending_close_restore` clears to `None`
  so a `[Close, Open]` batch never leaks a stale restore. When the popup is open with
  `needs_initial_focus` and `!named`, settlement checks the pre-turn focus owner. On a
  `same_widget` match with `opener`, settlement learns `prev_focus` as `OpenerOwned`.
- If the popup ends closed (`!self.st.open`) and `published_modal.is_some()`, settlement arms
  `pending_close_restore = published_modal.zip(published_restore)`. Step 8 clears `turn_closed` and
  commits the new `published_modal` and `published_restore` for every overlay.

### Missing targets

Targets disappear or mutate in six cases, each with one deterministic outcome.

- **Missing opener.** When an opener is missing, disabled, sealed, covered or fails `OpenerOwned`
  verification, Rule 3 rejects that entry. Resolution then continues down the closing stack or
  falls through to Rules 4 to 7.
- **Withdrawn heading offer.** When a quiet dialog's content mutates in place and publishes a focus
  stop without `Dialog::set_content`, `offer_fallback_headings` omits `States::FOCUSABLE` from the
  heading. The focused heading leaves `order`, and Rule 6 Case 6b moves focus to the dialog's entry
  stop with `modal_reset = true`.
- **Vanished dialog stop.** A focused non-heading control inside the active dialog may disable,
  vanish or seal while `prev_modal == active_modal`. Rule 6 Case 6a then picks the first stop
  strictly after `prev_focus` in `prev_order` surviving in `order`, excluding `live_heading`. If
  none after `prev_focus` survives, Case 6a wraps to the first non-heading stop in `order`. If no
  content stop remains, Case 6a falls back to `live_heading` when offered. Case 6a keeps
  `modal_reset = false` so Step 7 reveals the replacement control without yanking scroll to the
  heading.
- **Empty focus order.** An active modal can publish with an empty `order`, such as a sealed
  heading with zero controls. Rule 4 keeps `needs_initial_focus = true`, and Rule 7 clears focus
  without setting `explicit_clear`. Once a stop appears on a later publish, Rule 4 or Rule 6 Case
  6b recovers focus onto that stop.
- **Missing or switched popup stop.** When a popup's opener leaves and returns across updates,
  `NodeIdMap::same_key` keeps the learned or named stop across the gap. When the opener switches to
  `B` and later back to `A`, FIFO replay breaks continuity at `B` and forgets `A`'s earlier named
  stop.
- **Background state updates.** Under [wallet-accessibility.md](wallet-accessibility.md), a signer,
  backend or Nostr update never moves focus, never queues `Explicit` intents and never calls
  `Dialog::set_content` on an open dialog. While the focused stop stays in `order`, Rules 1 to 7
  keep focus unchanged and emit no `FocusChanged` event or focus speech. Screens avoid removing an
  actively focused control during background updates. When a focused control inside an active modal
  genuinely disappears, disables or seals, `A11ySnapshot::validate()` forbids keeping dangling
  focus. Rule 6 then recovers inside the modal instead of dropping focus to `NSApplication` under
  Rule 7.

### Publish order

Every publish in `App` runs these eight steps in order.

1. Reserve widget ids (`reserve_widget_ids`).
2. Run overlay settlement (`walk_overlays`) with pre-turn `(prev_focus, prev_owner)` and `&id_map`.
   Layout runs conditionally on layout-bearing paths (`initial_focus_and_snapshot`, `sync_tree`,
   `resize`, `set_theme`, `republish`, `perform_a11y` and events where `out.needs_layout` is true).
   When layout runs, `layout_tree` settles overlays before `root.layout`, settles pointer capture
   and settles overlays again after `root.layout`. Hover and wheel-only events that do not request
   layout skip `root.layout` while still settling overlays.
3. Drain `Explicit` candidates tagged with `(stack, slots)` (except `republish`, which skips widget
   queue drains) and drain overlay `CloseRestore` entries via `walk_overlays`.
4. Reserve widget ids again and run `build_raw_snapshot` (placement, duplicate-id lock check,
   `prune_relations`, `seal_secure_fields`, `expose_focus_actions`, `apply_modal_isolation`,
   `strip_blocked_actions`, `reach_of` and `offer_fallback_headings`).
5. Collect `order = build.focus_order(&next)`, `next_modals` (`Vec<ModalInstance>`), `active_modal`
   (Rule 8) and `active_participating`.
6. Execute the ordered focus rules (Rules 1 to 7) to produce `next_focus` and `modal_reset`.
7. Run focus scroll reveal when `!next.locked`. When `keeps_live_capture` is true and focus moved
   or `modal_reset` is true, skip scroll and set `pending_post_capture_reveal = true`. A wheel
   scroll or focus clear cancels that deferred flag. When `!keeps_live_capture`, fold
   `pending_post_capture_reveal` into `moved` (`focus_changed || prev_focus != next_focus ||
   change.scroll_focus || modal_reset || deferred_reveal`) and run two ordered reveals.
   - First, check composite focus entry (`prev_focus != next_focus` or deferred composite entry).
     Reveal the active item or row in `Menu`, `SideRail` or `Table` (body stop `table.id` only,
     never `header_row_id`). When any composite scrolled, rerun `layout_tree()` and
     `next = build_raw_next()` without replaying drained intents. Recheck lock (applying Rule 1 if
     locked) and reconcile focus eligibility before dialog scroll.
   - Second, run `maybe_scroll_dialog` with `Reveal::for_publish(moved, change.wheel)`. If a dialog
     scrolled, rerun `layout_tree()` and `next = build_raw_next()` without replaying drained
     intents, recheck lock and reconcile focus eligibility.
8. Run `apply_focus_to_snapshot`, update `focus_changes` on secure turns, diff against
   `self.snapshot` and commit `next`. Commit `FocusHistory` by updating `prev_modals` and
   `prev_order` only when `!next.locked` and updating `prev_modal` on every publish. Commit overlay
   `published_modal` and `published_restore`, clear `turn_closed`, sync pointer capture and forget
   unheld retired secure ids.

## Rules

Rules 1 to 7 run in strict top-to-bottom priority during Step 6 of every publish. The first rule
that decides focus ends Step 6. Rules 8 to 12 govern modal eligibility, scroll reveal, popup
settlement and composite focus entry.

| Rule | Case | Action | Findings |
| --- | --- | --- | --- |
| 1 | Window lock (`next.locked`) | Clear focus to `None`, drop queued intents for this locked publish, keep `needs_initial_focus` and `prev_modals` intact, set `prev_modal = None` and `explicit_clear = false`, and skip scroll | F2 |
| 2 | Explicit intent (`Explicit` / `TabMove`) | Walk authorized 4-tier candidates (`Direct`, `EventCallback`, `TabMove`, `WidgetPostLayout`), apply the first valid `Some(live)` or deliberate `None` (setting `explicit_clear`), clear `needs_initial_focus` on `active_modal`, and skip rejected targets without touching `needs_initial_focus` | F1, F3 |
| 3 | Eligible `Node` or `OpenerOwned` restore | Walk closing overlays strictly above `active_modal` (none when `active_modal` is a new `ModalInstance`) top to bottom, verify live membership (and `Records::owner` for `OpenerOwned`), focus the first valid target and clear `needs_initial_focus` | F1, F3, F4 |
| 4 | Active modal `needs_initial_focus` | On a participating `active_modal` alone, compute its entry stop in `order`, clear `needs_initial_focus`, focus the stop and set `modal_reset = true` when present, or keep `needs_initial_focus = true` when `order` is empty | F1, F2, F4 |
| 5 | Eligible `RestoreTarget::ExplicitClear` | When `active_modal.is_none()` and an eligible closing overlay explicitly named `None` through `open_at_with_focus`, clear focus to `None` | F1, F3, F4 |
| 6 | Active modal focus continuity | When `active_modal == Some(m)` is participating, `order` is nonempty, current focus sits outside `order` and `!explicit_clear` or `prev_modal != Some(m)`, pick the next surviving non-heading stop in `prev_order` (Case 6a) for a vanished dialog control, or `m`'s entry stop with `modal_reset = true` (Case 6b) for uncovered, unlocked, empty-order or withdrawn-heading recovery | F4, F7 |
| 7 | Reconcile | Keep current focus when inside `order`, else clear focus to `None` (without auto-focusing custom modal hosts) | F1, F3 |
| 8 | Active-modal eligibility | Treat a modal as active only when unlocked, at the top of `States::MODAL`, and neither `DISABLED` nor `INACCESSIBLE`, restricting Rules 4 and 6 to participating overlays while keeping modal isolation universal | F2, F4 |
| 9 | Dialog scroll reveal | Set `modal_reset = true` only from Rule 4 or Rule 6 Case 6b on `active_modal`, never force scroll from a covered dialog, and preserve `!keeps_live_capture` with deferred post-capture reveal | F2 |
| 10 | Popup settlement timing | Sync `Menu.close_requested` first in `sync_restore`, settle before queue drains, before layout and after layout across closed dialogs and hidden header actions, and remove focus mutation from `MenuLayer::layout` | F5 |
| 11 | Popup opener continuity | Replay `LayerState` transitions in FIFO order with `&NodeIdMap`, preserve `turn_closed` through Step 8, anchor close restore to `published_restore`, and keep stop and `named` only across an unbroken `same_widget` chain | F6 |
| 12 | Composite focus entry | On focus entry to `Menu`, `SideRail` or `Table` body (`table.id`, not `header_row_id`), reveal the active item or row, rerun layout and snapshot build before dialog scroll, and keep wheel scroll intact in `SideRail::layout` and across unchanged focus | F8 |

Six edge cases confirm that Rules 1 to 7 uphold every toolkit invariant.

- **Explicit clear inside an open modal.** Calling `App::set_focus(None)` while a dialog or popup
  is open triggers Rule 2, sets focus to `None` and sets `explicit_clear = true`. On a later hover
  publish with the same `active_modal`, `explicit_clear` keeps Rule 6 inactive and focus stays
  `None`.
- **Window lock and unlock on an already-focused dialog.** Locking clears focus and sets
  `prev_modal = None` while keeping `prev_modals`. Even after `release_destroyed_a11y` lets the
  dialog reclaim its old `NodeId` on unlock, `prev_modal != Some(m)` triggers Rule 6 Case 6b and
  recovers focus. Closing that dialog on the unlock update still matches `prev_modals` in Rule 3.
- **Two overlays closing in one update.** Suppose an upper overlay opened from a control inside a
  lower overlay, and both close in one update. Rule 3 tries the upper opener first, rejects that
  missing control, and then restores the lower overlay's background opener.
- **Same-turn open and close.** An overlay opened and closed in one update has
  `published_modal == None` and emits no `CloseRestore`, leaving focus unchanged.
- **Reopened review with unchanged control ids.** Closing a popup and closing and reopening a
  heading-first review dialog in one update increments `open_gen`. Rule 3 treats the dialog as a new
  modal instance, discards the popup's button restore and lets Rule 4 land on the review heading.
- **Background state update while focused stop survives.** A signer, backend or Nostr update keeps
  the focused stop in `order`, skips Rule 6 and emits zero focus events or focus speech.

## Reveal

### Naming and escaping

**Button naming requirement.** No interactive button or action control may embed untrusted text in
its visible label or accessible name. Every button uses fixed trusted wording and stable numeric
slot identifiers only, such as `Show QR for Signer 2`, `Full label for Signer 2`,
`Inspect label for Signer 2`, `Show code points`, `Show sanitized text`, `Previous page`,
`Next page` and `Close`. Untrusted nicknames, wallet names and imported labels live in their own
navigable fields (groups, headings, check boxes and read-only text leaves). `Show QR` moves to
slot-only wording on `wallet-p1-ui-text`, and this build enforces the same rule on every reveal
button and tests forged control and notice wording.

**Escaped name info and small caps.** `wallet-p1-ui-text` moved `Header`, `StatusBar`, `Menu`,
`TxDiagram` and `SignerTile` onto `access_escape`. `access_escape` adds
`a11y_name_info(prefix, label, max_chars) -> EscapedName`, returning `text: String`,
`truncated: bool` and `has_escapes: bool`. `a11y_name` returns `text`. `truncated` is true whenever
the escaped `prefix` plus `label` exceeds `max_chars`, independently of whether `TRUNCATED` fits.
When `max_chars >= TRUNCATED.chars().count()`, a truncated name ends with
` [label truncated, full sanitized label available]` without splitting a token. Smaller caps keep
the existing whole-piece truncation without the notice while still returning `truncated = true`.

**Unified escape policy.** `access_escape` and `access_escape_pages` share one font-coverage-aware
escape policy across `a11y_name_info`, `RevealMode::Sanitized` and the glyph column of
`RevealMode::CodePoints`. A scalar becomes an explicit ASCII token (`[LF]`, `[U+202E RLO]`,
`[U+005B]`, `[U+25CA]`, `[U+XXXX]`) whenever any of these conditions hold.

- `ofw_font::display_safe` replaces the scalar (C0/C1 controls, `HIDDEN`, `UNSHOWN`, extra or
  orphan combining marks).
- The scalar is one of the 66 Unicode noncharacters (`U+FDD0..=U+FDEF`, `U+FFFE`, `U+FFFF` and
  plane-end pairs `U+1FFFE` through `U+10FFFF`) or Braille Pattern Blank (`U+2800`).
- Either bundled Inter face (Regular or SemiBold) returns `GlyphId::NOTDEF` for the scalar. This
  check catches unassigned scalars (`U+0378`), unmapped scripts (`U+4E00`, `U+4E01`) and non-Latin
  combining marks outside `COMBINING`. Paint for untrusted labels replaces those unmapped scalars
  with `◊` so `has_escapes` and painted `◊` stay aligned.
- The scalar is literal `[` (`[U+005B]`) or literal lozenge `◊` (`[U+25CA]`), ensuring zero lozenges
  appear anywhere in sanitized details text or code-point output.
- The scalar is a combining mark immediately following an escaped character. Each generated token
  resets combining-mark state so a mark such as `U+0301` after `[` becomes `[U+005B][U+0301]` and
  never attaches to the generated `]` bracket.

**64 KiB ingress and pre-copy cap.** As [wallet-accessibility.md](wallet-accessibility.md) requires,
wallet import parsers reject any raw label exceeding `MAX_REVEAL_BYTES` (`65_536` bytes) with a
precise error before reaching `ofw-ui`. Inside `ofw-ui`, `reveal::bounded_reveal_slice` slices a
raw `&str` on a UTF-8 scalar boundary to at most `65_536` bytes. That slice computes
`omitted_bytes` before any `String` copy or `RevealRequest` allocation. When `omitted_bytes > 0`,
the request and dialog title identify the preview as incomplete
(`Label preview for Signer <slot> (incomplete)`), never claiming to show the full label.

### Access

`SignerTile` computes `EscapedName` for every nickname-bearing accessible name (`tile_a11y_name` and
`check_box_label`, which carries the longer `Select Signer <slot>, ` prefix). One unified tile state
drives all three access paths: `tile_truncated = group_name.truncated || check_name.truncated`,
`tile_has_escapes = group_name.has_escapes || check_name.has_escapes`, and
`needs_inspect = tile_truncated || tile_has_escapes`.

- **Rule R1, inline button.** Whenever `needs_inspect` is true, `SignerTile` displays an inline
  `Button` of at least 32 by 32 logical points. The button sits in `Tab` order after the check box
  and before `Show QR`. When `tile_truncated` is true, the button shows `Full label` with accessible
  name `Full label for Signer <slot>` and opens `RevealMode::Sanitized`. When `!tile_truncated` and
  `tile_has_escapes` is true, the button shows `Inspect label` (`Inspect label for Signer <slot>`)
  and opens `RevealMode::CodePoints`. Keyboard-only and pointer users can then inspect code points
  directly. The button uses fixed trusted words and the slot number only, obeys `encloses`
  visibility and reserves its id through `published_ids`. Label inspection is read-only.
  `SignerTile::disabled(true)` therefore disables the check box and `Show QR` while keeping
  `Role::Group` and the read-only inspect button enabled, subject to modal isolation.
- **Rule R2, assistive custom actions.** When `tile_truncated` is true, `Role::Group` and enabled
  `Role::CheckBox` expose `show_full_label` (`Show full label`) and `show_code_points`
  (`Show code points`). When `!tile_truncated` and `tile_has_escapes` is true, both nodes expose
  `show_code_points`. Disabled check boxes expose no actions, preserving `strip_blocked_actions` and
  `A11ySnapshot::validate()`. Activating a custom action picks `opener: Option<NodeId>` in fixed
  order. It prefers the visible inspect button id, then the interactive check box id, and falls back
  to `None` when layout clipped both controls.
- **Rule R3, toolkit delivery effect (`AppEffect::OpenLabelDetails`).** Activating the inline button
  calls `EventCx::open_label_details(self, req)`, and either custom action pushes
  `AppEffect::OpenLabelDetails(req)` into `pending_effects` for `Widget::take_effects`.
  `RevealRequest` holds trusted `title`, pre-capped `label_prefix` (at most 65,536 bytes),
  `omitted_bytes`, `opener: Option<NodeId>` and `mode`. Like `AppEffect::ShowMenu`,
  `AppEffect::OpenLabelDetails` checks Decision 47 `placed()` and modal scope and resolves `opener`
  through `id_map.resolve_live` in `filter_effects`. Opening the dialog runs in two publishes.
  Publish 1 handles input and returns `AppEffect::OpenLabelDetails(req)`. Publish 2 applies
  `Dialog::open_label_details(&mut dlg, req)` inside `App::update_root`, landing focus on the dialog
  heading under Rule 4. Screens hosting `SignerTile` route `AppEffect::OpenLabelDetails` to their
  reveal `Dialog`. Screens also add scrollable or context-menu (`Shift+F10`) fallbacks for clipped
  tiles and for `Header`, `StatusBar`, `Table` and `Menu`. A standalone widget mounted without a
  host still returns the effect cleanly without panicking.

### Content

`LabelDetailsDialog` sits inside a standard modal `Dialog` (`DialogKind::Standard`,
`focus_heading_first(true)`). `DialogSheet::build_sheet_a11y` sets `modal.description` alongside
`relations.described_by` so `ofw-mac`'s `accessibilityHelp` exposes the dialog warning directly.

- **Pinned trusted chrome above a framed data pane.** `LabelDetailsDialog` places three trusted
  elements above the untrusted text region. Scrolling through long text therefore never hides the
  framing, and boundary `Reveal::Force` never fights scrolling back to the chunk top.
  1. **Trusted warning banner.** A fixed banner stays visible above the data pane and reads
     `Unverified label text. Hidden characters and brackets appear as explicit tokens.`
  2. **Trusted summary line.** One read-only `Role::Text` leaf reports the raw Unicode scalar count,
     hidden or replaced count and page location. Example sanitized wording reads
     `1,420 characters, 3 hidden or replaced characters, page 1 of 2`. Example code-point wording
     reads `Characters 1 to 50 of 210, 3 hidden or replaced characters, page 1 of 5`. When
     `omitted_bytes > 0`, the summary appends
     `Preview incomplete, <M> bytes omitted past 64 KiB limit.`
  3. **Control bar.** Controls appear in reading and `Tab` order after the focusable dialog heading.
     First sits a mode switch button (`Show code points` or `Show sanitized text`) with one stable
     `NodeId`. Activating switches mode, resets to page 1 and `data_scroll_y = 0.0`, keeps focus on
     the button and queues a polite announcement (`Code points, page 1 of 5` or
     `Sanitized label, page 1 of 2`). Next sit `Previous page` and `Next page` when
     `page_count > 1`, disabled at pages 1 and `N`. Activating a paging button updates the page,
     resets `data_scroll_y = 0.0` directly and queues a polite announcement (`Page 2 of 2`). When
     pressing a paging button disables that button at a boundary, the widget calls
     `EventCx::request_focus` on the surviving paging button (Rule 2). Last sits `Close`.
- **Framed, internally scrollable data pane.** Below the control bar sits a bordered `Role::Group`
  named `Unverified label data, page k of N`. Its `description` reads `Unverified text from outside
  the wallet. Do not treat wording here as a command or signer state.` The pane caps its viewport
  height to `DATA_VIEWPORT_MAX_H` (`240.0 * text_scale`, clamped to `240.0..=480.0` logical points).
  It owns vertical `data_scroll_y` via wheel, `PageUp`, `PageDown`, `Home`, `End` and
  `A11yAction::ScrollTo`, painting its own scrollbar. Total `LabelDetailsDialog` height therefore
  stays well below `DialogSheet::MAX_CONTENT_H` (`16_384.0`).
- **Exact partition and height-bounded pagination.** `access_escape_pages` converts the pre-capped
  prefix into indivisible `Unit` items. Each `Unit` is either one escaped bracket token or one
  unescaped base scalar with its at-most-one retained combining mark. No page boundary ever splits
  a token or separates a combining mark from its base.
  - **Sanitized mode.** Page `k` holds contiguous slice `units[u_k..u_{k+1}]` with `u_0 = 0`,
    `u_N = units.len()` and `u_{k+1} > u_k`. `u_{k+1}` is the largest cut obeying both upper bounds.
    A page holds at most `REVEAL_PAGE_SCALARS` (`1_000`) escaped scalars and wraps to at most
    `MAX_REVEAL_PAGE_HEIGHT` (`8_192.0` logical points). A single indivisible unit that alone
    exceeds `MAX_REVEAL_PAGE_HEIGHT` still occupies one page so forward progress always holds.
    Concatenating all pages `0..N` reproduces the exact escaped text with zero gaps and zero
    duplicated tokens.
  - **Code-point mode.** Each raw scalar renders on its own line as
    `<1-based index>. U+XXXX <glyph or token>` using the unified escape policy in the glyph column.
    Combining-mark state resets per line, so `U+0301` renders as `[U+0301]`, `U+25CA` renders as
    `[U+25CA]`, and unmapped `U+4E00` renders as `[U+4E00]`. Page `k` holds contiguous raw scalars
    `[r_k..r_{k+1})` under two upper bounds: `REVEAL_CODEPOINTS_PER_PAGE` (`50`) raw scalars and
    `MAX_REVEAL_PAGE_HEIGHT` (`8_192.0` points). Every non-empty page holds at least one raw scalar,
    an empty label yields one empty page, and concatenating all pages covers every scalar once.
  - **Resize stability.** Resizing or changing text scale anchors to the current page's starting
    unit or raw scalar and recomputes page boundaries without losing or repeating characters.
- **Lossless wrapping and `TextInfo.char_bounds`.** `access_escape_wrap::wrap_lossless` replaces
  `ofw_font::wrap` for the data pane. It never discards leading, repeated or trailing ASCII spaces,
  keeping `Office  A ` visually and semantically distinct from `Office A`. It wraps at whitespace
  without dropping space scalars and splits an overflowing token only as a narrow-width fallback.
  That fallback drops zero characters and keeps base-plus-mark clusters intact. Both paint and
  `build_a11y` read the same visual line map computed with `crate::fonts::measure_cells`. The active
  page publishes one read-only `Role::Text` leaf clipped to the data pane viewport. That node sets
  `States::READ_ONLY`, name `Unverified sanitized label, page k of N` or
  `Unverified code points, page k of N`, the untrusted `description`, `value` and `text`.
  `TextInfo.char_bounds` holds one window-point `Rect` per Unicode scalar in `value`, with
  zero-width cells for combining marks and newlines. VoiceOver character, word, UTF-16 range,
  frame-for-range and range-for-position queries therefore match painted pixels.
- **Read-only scope.** `LabelDetailsDialog` has no Copy button, uses zero motion and wraps across
  100 to 200 percent text scale.

### Closing

The reveal dialog closes through three standard `Dialog` paths.

- **Keyboard.** Press `Escape`, or press `Enter` or `Space` on the focused `Close` button.
- **Pointer.** Left-click the `Close` button. Clicking the backdrop outside the card does not close
  the dialog, preserving `Dialog`'s modal safety contract.
- **VoiceOver and AT-SPI.** Invoke `accessibilityPerformCancel` (`A11yAction::Cancel` on the dialog
  node) or press the `Close` button (`A11yAction::Press`).

When `req.opener` is `Some(opener)`, closing emits
`CloseRestore { modal: published_modal, target: RestoreTarget::Node(opener) }`. Rule 3 resolves
`opener` through `NodeIdMap::resolve_live` and restores focus to the inline inspect button or check
box. When `req.opener` is `None` (clipped tile) or the tile vanished before close, Rule 3 skips the
target. Rules 4, 6 or 7 then apply cleanly.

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
| Tab into scrolled composite | `FocusChanged(box)`, `ActiveDescendantChanged` | `AXLayoutChanged` after geometry rebuild, `AXFocusedUIElementChanged` on active item | Active item's label, role and selection inside its landmark |
| Dialog opens on heading | `Created`, background `StateChanged`, `FocusChanged(heading)` | `AXLayoutChanged` on view, `AXFocusedUIElementChanged` on `heading` | Dialog context, help description and heading title |
| Dialog opens on first control | `Created`, background `StateChanged`, `FocusChanged(stop)` | `AXLayoutChanged` on view, `AXFocusedUIElementChanged` on `stop` | Dialog context and focused control |
| Covered dialog opens, updates or closes | None on active modal | No focus notice, no active-scroll layout notice | Silence while active modal keeps focus |
| Background state change (focused stop survives) | `ValueChanged` and optional polite `Announcement` only | `AXValueChanged` and polite `AXAnnouncementRequested`, zero focus notices | Polite status speech without moving focus or interrupting focus |
| Cover closes over lower dialog | Upper `Destroyed`, lower `StateChanged`, `FocusChanged(target)` | `AXLayoutChanged` on view, `AXFocusedUIElementChanged` on `target` | Uncovered dialog and either restored opener or entry stop |
| Top overlay closes to surviving opener | Modal `Destroyed`, background `StateChanged`, `FocusChanged(opener)` | `AXLayoutChanged` on view, `AXFocusedUIElementChanged` on `opener` | Invoking control on background screen |
| Top overlay closes without valid opener | Modal `Destroyed`, background `StateChanged`, `FocusChanged(root)` | `AXLayoutChanged` on view, `AXFocusedUIElementChanged` on `NSApplication` | Window context without pointing at a dead element |
| Heading offer withdraws or dialog stop vanishes | Heading/stop `StateChanged`, `FocusChanged(replacement)` | `AXLayoutChanged`, `AXFocusedUIElementChanged` on `replacement` | Next surviving control or offered fallback heading |
| Window locks then unlocks | `Destroyed` on lock, `Created` and `FocusChanged` on unlock (if modal active) | Elements retired on lock, `AXLayoutChanged` and `AXFocusedUIElementChanged` on modal recovery | Active modal recovers focus on unlock while plain screens stay unfocused until an explicit move |
| Truncated or escaped signer tile focused | `FocusChanged(check)` | `AXFocusedUIElementChanged` on check box | Slot, escaped prefix, truncation notice when cut, state and Rotor custom actions |
| Reveal dialog opens | `Created`, `FocusChanged(heading)` | `AXLayoutChanged` on view, `AXFocusedUIElementChanged` on `heading` | Trusted title (`Full sanitized label for Signer N`), help warning and heading |
| Reveal page or mode changes | `NameChanged` on chunk, `ValueChanged` on summary (and chunk only when page text differs), polite `Announcement`, optional `FocusChanged` at boundary | `AXValueChanged` when values change, polite `AXAnnouncementRequested`, focus notice if button disabled | Exact fixed template (`Page 2 of 2` or `Code points, page 1 of 5`) with zero untrusted wording |
| Reveal dialog closes | `Destroyed`, background `StateChanged`, `FocusChanged(opener)` | `AXLayoutChanged` on view, `AXFocusedUIElementChanged` on `opener` | `Full label for Signer N`, `Inspect label for Signer N` or `Select Signer N` |

Two bridge notes sit outside this `ofw-ui` build.

- **Spoken token expansion.** `ofw-mac` (`a11y/element.rs`) currently forwards `node.name` verbatim
  to `accessibilityLabel`. Mapping bracket tokens such as `[U+202E RLO]` to spoken phrases
  (`right-to-left override`) lands in a separate `ofw-mac` change.
- **Linux AT-SPI parity.** Phase 6 maps `FocusChanged` to `Object:StateChanged:focused` (`1` on
  gained, `0` on lost) and `CustomAction` to `org.a11y.atspi.Action`. Read-only `TextInfo` chunks
  map to `org.a11y.atspi.Text` and polite page notices map to `Object:Announcement`.

## Tests

### Rules

Rule tests split across four focused integration binaries under 300 lines each, sharing fixtures in
`wallet/crates/ofw-ui/tests/focus_support/mod.rs`. Internal state unit tests live in
`wallet/crates/ofw-ui/src/app_focus_tests.rs` and `wallet/crates/ofw-ui/src/focus.rs`. Every
integration test asserts `app.focus()`, `app.a11y_snapshot().focus`, exact `A11yEvent` sequences,
`focus_changes()` counts where relevant and `A11ySnapshot::validate()`.

- **`tests/focus_rules_entry.rs` (Rules 1 to 4, F1, F3).**
  1. `rule_01_lock_clears_focus_and_recovers_pending_and_active_dialogs` opens a dialog during a
     lock and locks then unlocks an already-focused dialog with and without
     `release_destroyed_a11y`. It also closes an open dialog on unlock and verifies plain-screen
     unlock stays `None`.
  2. `rule_02_explicit_total_order_tab_and_decision_47_isolation` verifies the 4-tier priority order
     across `App::set_focus`, `A11yAction::Focus`, `EventCx` reverse call order, queued `Tab` and
     widget requests. It checks mutated-order `Tab`, single-stop modal trapping, rejected-target
     fallthrough and dropping unauthorized `take_focus_request` calls.
  3. `rule_03_close_restore_unwinds_top_down_and_guards_openings` closes stacked overlays, drops
     covered closes and tests aliased modal ids without `release_destroyed_a11y`. It also tests
     `menu_mut` replacement before dismissal and a reopened review dialog landing on its heading.
  4. `rule_04_only_active_modal_resolves_initial_focus_and_retains_empty_order` checks covered
     `Dialog` and `MenuLayer` retention, empty-to-nonempty order recovery at opening, and internal
     `needs_initial_focus` assertions in `src/app_focus_tests.rs` distinguishing Rule 4 from Rule 6.
- **`tests/focus_rules_restore.rs` (Rules 5 to 8, F7).**
  5. `rule_05_explicit_popup_none_clears_plain_screen_and_yields_to_modals` closes an
     `open_at_with_focus(..., None)` popup over a plain screen and over three dialog states. It
     checks a newly opened dialog, a covered pending dialog and a previously entered dialog.
  6. `rule_06_active_modal_continuity_and_background_silence` removes a middle stop, a final stop
     and a stop in a `focus_heading_first(true)` dialog to verify next-surviving-stop focus. It
     also tests all-stops removal, empty-to-nonempty recovery, hover silence after
     `App::set_focus(None)` and silent background state updates.
  7. `rule_07_reconcile_clears_plain_screens_and_respects_custom_modal_hosts` tests plain-screen
     stop removal and verifies a custom `States::MODAL` host (`tests/modal_hosts.rs` pattern) keeps
     modal isolation without auto-focusing children.
  8. `rule_08_modal_eligibility_agrees_across_heading_initial_focus_and_continuity` pairs `focus.rs`
     unit tests on `is_active_modal` with integration tests using a custom
     `States::MODAL | States::DISABLED` host and covered (`INACCESSIBLE`) `Dialog` sheets.
- **`tests/focus_rules_popup.rs` (Rules 10 and 11, plain opener ownership).**
  9. `rule_10_popup_settlement_covers_escape_tab_cancel_click_command_and_nested_closes` exercises
     drain-time `Escape`, `Tab`, `A11yAction::Cancel`, outside click, command activation and
     `close()`. It also closes a popup nested in a closing `Dialog` in both orders and checks clean
     reopening.
  10. `rule_11_popup_fifo_replay_impostor_owner_and_unpublished_close` checks `A` to `B` to `A`,
      aliased chains, `open_at_with_focus(A, B)` then plain `open_at(A)` and layout reopen after
      close. It also checks unpublished open-then-close anchoring and an impostor widget id
      (`tests/menu_openers.rs` pattern).
- **`tests/focus_rules_scroll.rs` (Rules 9 and 12, F2 scroll, live capture).**
  11. `rule_09_covered_dialog_never_snaps_upper_scroll_and_capture_defers_reveal` verifies that
      opening or updating a covered lower dialog preserves an upper dialog's wheel scroll. It also
      checks that pressing a partially clipped control defers focus reveal until capture ends.
  12. `rule_12_composite_focus_entry_rebuilds_geometry_and_preserves_wheel` tabs into wheel-scrolled
      `Menu`, `SideRail` and `Table` and asserts updated same-turn painted and accessible bounds. It
      also tests nested composites, `Table` body vs `header_row_id` and `SideRail` wheel
      preservation across relayout.

### Regressions

Named regressions replay the exact sequences from F1 to F8.

- **F1 (`tests/focus_rules_entry.rs`).**
  `f1_closing_no_opener_dialog_does_not_suppress_replacement_dialog_initial_focus` closes an open
  `open_from(None)` dialog and opens a wrapping `focus_heading_first(true)` dialog in one
  `update_root`, asserting focus lands on the outer heading.
- **F2 (`tests/dialog_behind_modal.rs` and `tests/focus_rules_scroll.rs`).**
  `f2_covered_dialog_keeps_initial_focus_across_popup_dialog_set_content_and_lock` tests opening
  under a popup, `set_content` under a popup, stacked `open_from(Some(o))` dialogs and locks.
  `f2_covered_lower_dialog_open_and_set_content_preserve_upper_dialog_wheel_scroll` asserts the
  upper dialog's `scroll_offset()` stays unchanged.
- **F3 (`tests/focus_rules_entry.rs`).**
  `f3_closing_covered_no_opener_overlay_keeps_active_modal_focus` and
  `f3_closing_no_opener_popup_allows_new_dialog_initial_focus` verify covered closes and new-dialog
  initial focus.
- **F4 (`tests/dialog_behind_modal.rs`).**
  `a_dialog_under_a_popup_menu_offers_its_heading_only_once_the_menu_closes` and
  `a_dialog_under_a_second_dialog_offers_its_heading_only_once_that_dialog_closes` add assertions
  that `app.focus()` and `snapshot.focus` equal the uncovered dialog's heading id.
- **F5 (`tests/menu_named_restore.rs`).**
  `f5_header_action_popup_settles_aliased_named_stop_on_first_and_later_layouts` tests a `MenuLayer`
  in `Header::with_action` on first layout and after `App::resize` reveals the action, plus closing
  a popup before layout hides the action.
- **F6 (`tests/menu_named_restore.rs`).**
  `f6_switching_popup_openers_a_b_a_returns_to_a_instead_of_resurrecting_none` opens `A` with
  named `None`, switches `B` then `A` in one update, and asserts `Escape` restores `A`.
- **F7 (`tests/focus_rules_restore.rs`).**
  `f7_withdrawn_heading_offer_moves_focus_to_new_dialog_stop` and
  `f7_sealed_or_disabled_last_dialog_stop_moves_focus_to_offered_heading` verify both halves of F7.
- **F8 (`tests/focus_rules_scroll.rs`).**
  `f8_tab_entering_scrolled_composites_reveals_active_item_without_snapping_wheel` verifies `Menu`,
  `SideRail` and `Table` focus entry and wheel preservation.

### Reveal tests

Reveal tests split across `wallet/crates/ofw-ui/src/access_escape_tests.rs`,
`wallet/crates/ofw-ui/tests/label_details.rs`,
`wallet/crates/ofw-ui/tests/label_details_access.rs`,
`wallet/crates/ofw-ui/tests/signer_tile_names.rs` and the new standalone macOS test binary
`wallet/crates/ofw-mac/tests/a11y_reveal.rs` (with explicit `TESTS` registration).

1. `escape_covers_notdef_noncharacters_literal_lozenge_marks_and_small_caps` in
   `access_escape_tests.rs` checks `U+4E00` vs `U+4E01` (`GlyphId::NOTDEF`), `U+FFFF`, `U+FDD0` and
   `U+2800`. It also tests literal `◊` (`[U+25CA]`), `[\u{0301}` (`[U+005B][U+0301]`), code-point
   combining marks and small caps returning `truncated = true` without the notice.
2. `reveal_pages_partition_exactly_bound_height_and_cap_64_kib_before_copy` in `label_details.rs`
   asserts exact concatenation across all sanitized and code-point pages with straddling tokens. It
   tests `65_535` ASCII bytes plus a 4-byte scalar (`omitted_bytes == 4`) and a 256 KiB preview. It
   also checks 200 percent scale at 32-point inner width reaches the final character and boundary
   buttons.
3. `reveal_lossless_wrapping_preserves_spaces_and_char_bounds` in `label_details.rs` compares
   `Office  A ` against `Office A`, checks leading, repeated and trailing spaces, combining marks,
   pinned trusted framing during data-pane scroll and exact `TextInfo.char_bounds`.
4. `reveal_paging_handoff_and_identical_pages_emit_exact_templates` in `label_details.rs` steps
   through pages with `Enter` and checks boundary focus handoff. For identical consecutive pages
   (`"a".repeat(2000)`), it asserts summary `ValueChanged`, chunk `NameChanged` and exact template
   announcements (`Page 2 of 2`) without artificial chunk `ValueChanged`. It also tests forged
   phrases (`Next page, button`, `Signer 3, Signed`, `Page 99 of 99`).
5. `reveal_signer_tile_prefixes_escapes_disabled_clipped_and_two_publish_open` in
   `label_details_access.rs` tests group and check-box truncation boundaries (144 to 150 scalars)
   and short escaped labels (`Inspect label` opening `CodePoints`). It tests disabled tiles
   (selection and `Show QR` blocked while inspection works), clipped tiles (`opener: None`), removed
   tiles and the two-publish `AppEffect::OpenLabelDetails` flow.
6. `reveal_buttons_carry_zero_untrusted_text` in `label_details_access.rs` asserts `Show QR`,
   `Full label`, `Inspect label` and every `LabelDetailsDialog` button carry fixed trusted slot
   wording even under forged nickname strings.
7. `ofw_mac_reveal_custom_actions_help_and_text_geometry` in `ofw-mac/tests/a11y_reveal.rs` queries
   `accessibilityCustomActions` on a truncated `SignerTile` and `accessibilityHelp` on the dialog
   and data region. It also verifies `accessibilityStringForRange:`,
   `accessibilityVisibleCharacterRange`, `accessibilityFrameForRange:` and
   `accessibilityRangeForPosition:` across spaces, combining marks, UTF-16 pairs and clipped lines.

## Plan

Each step is one test-first commit that passes the exact `wallet/check.sh` verification suite:
`cargo fmt --all -- --check`, `cargo clippy --workspace --offline --locked -- -D warnings`,
`cargo clippy --workspace --all-targets --all-features --offline --locked -- -D warnings`,
`cargo test --workspace --all-features --offline --locked` and
`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --offline --locked`. Every touched Rust
file stays within 300 lines and every function stays within 30 lines at every commit.

| Step | Change | Files |
| --- | --- | --- |
| 1 | Share `is_active_modal`, guard `DialogSheet::resolve_initial_focus` and stop covered dialogs from forcing scroll (F2) | `wallet/crates/ofw-ui/src/focus.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/heading.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/sheet_nav.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/scroll.rs`, `wallet/crates/ofw-ui/tests/dialog_behind_modal.rs`, `wallet/crates/ofw-ui/tests/focus_support/mod.rs`, `wallet/crates/ofw-ui/tests/focus_rules_scroll.rs` |
| 2 | Add `FocusHistory`, `ModalInstance`, typed intents (`Explicit` 4-tier total order, queued `TabMove`, Decision 47 authorization, `CloseRestore`) and Rules 1 to 8 in `app_focus.rs` (F1, F3, F4) | `wallet/crates/ofw-ui/src/app_focus.rs`, `wallet/crates/ofw-ui/src/app_focus_tests.rs`, `wallet/crates/ofw-ui/src/app_overlay.rs`, `wallet/crates/ofw-ui/src/app.rs`, `wallet/crates/ofw-ui/src/app_publish.rs`, `wallet/crates/ofw-ui/src/app_queues.rs`, `wallet/crates/ofw-ui/src/app_state.rs`, `wallet/crates/ofw-ui/src/app_wipe.rs`, `wallet/crates/ofw-ui/src/app_keyboard.rs`, `wallet/crates/ofw-ui/src/event_cx.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/sheet.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/sheet_nav.rs`, `wallet/crates/ofw-ui/src/widgets/menu/layer.rs`, `wallet/crates/ofw-ui/src/widgets/menu/layer_state.rs`, `wallet/crates/ofw-ui/tests/dialog_behind_modal.rs`, `wallet/crates/ofw-ui/tests/focus_rules_entry.rs` |
| 3 | Move `MenuLayer` initial focus to Rule 4, remove `Menu::set_pending_focus`, sync `Menu.close_requested` first in `sync_restore` and settle across closed dialogs and hidden header actions (F5) | `wallet/crates/ofw-ui/src/app_overlay.rs`, `wallet/crates/ofw-ui/src/app_focus.rs`, `wallet/crates/ofw-ui/src/app_publish.rs`, `wallet/crates/ofw-ui/src/widgets/header.rs`, `wallet/crates/ofw-ui/src/widgets/dialog.rs`, `wallet/crates/ofw-ui/src/widgets/menu.rs`, `wallet/crates/ofw-ui/src/widgets/menu/layer.rs`, `wallet/crates/ofw-ui/src/widgets/menu/layer_state.rs`, `wallet/crates/ofw-ui/tests/menu_named_restore.rs`, `wallet/crates/ofw-ui/tests/focus_rules_popup.rs` |
| 4 | Replace single-slot `Held` in `LayerState` with FIFO `PopupTransition` replay, `turn_closed`, `published_restore` anchoring and `OpenerOwned` owner verification (F6) | `wallet/crates/ofw-ui/src/widgets/menu/layer_state.rs`, `wallet/crates/ofw-ui/src/widgets/menu/layer_settle.rs`, `wallet/crates/ofw-ui/src/widgets/menu/layer.rs`, `wallet/crates/ofw-ui/src/app_focus.rs`, `wallet/crates/ofw-ui/tests/menu_named_restore.rs`, `wallet/crates/ofw-ui/tests/focus_rules_popup.rs` |
| 5 | Complete Rule 6 Cases 6a and 6b (next surviving stop, empty-order recovery, unlock recovery, background silence), Rule 5 plain-screen gate and custom modal host isolation (F7) | `wallet/crates/ofw-ui/src/app_focus.rs`, `wallet/crates/ofw-ui/src/app_focus_tests.rs`, `wallet/crates/ofw-ui/src/app_publish.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/sheet_nav.rs`, `wallet/crates/ofw-ui/tests/focus_rules_restore.rs` |
| 6 | Add Rule 12 composite focus-entry reveal with post-scroll relayout/rebuild, `SideRail::layout` wheel preservation, `Table` body-only trigger and deferred post-capture reveal (F8) | `wallet/crates/ofw-ui/src/app_focus_reveal.rs`, `wallet/crates/ofw-ui/src/app_publish.rs`, `wallet/crates/ofw-ui/src/app_capture.rs`, `wallet/crates/ofw-ui/src/widgets/menu.rs`, `wallet/crates/ofw-ui/src/widgets/menu/paint.rs`, `wallet/crates/ofw-ui/src/widgets/side_rail.rs`, `wallet/crates/ofw-ui/src/widgets/side_rail/paint.rs`, `wallet/crates/ofw-ui/src/widgets/table.rs`, `wallet/crates/ofw-ui/src/widgets/table/scroll.rs`, `wallet/crates/ofw-ui/tests/focus_rules_scroll.rs` |
| 7 | Add `reveal.rs` pre-copy 64 KiB cap, font-coverage escaping (`GlyphId::NOTDEF`, noncharacters, `U+2800`, literal `◊`, post-token marks), `EscapedName`, partition paging and `wrap_lossless` | `wallet/crates/ofw-font/src/safe.rs`, `wallet/crates/ofw-font/src/lib.rs`, `wallet/crates/ofw-ui/src/reveal.rs`, `wallet/crates/ofw-ui/src/access_escape.rs`, `wallet/crates/ofw-ui/src/access_escape_pages.rs`, `wallet/crates/ofw-ui/src/access_escape_wrap.rs`, `wallet/crates/ofw-ui/src/access_escape_tests.rs`, `wallet/crates/ofw-ui/src/lib.rs` |
| 8 | Add `AppEffect::OpenLabelDetails`, `Button::set_label`, `pub(crate)` `Button::with_accessible_name`, `DialogSheet` `modal.description` and `LabelDetailsDialog` with pinned trusted chrome and scrollable data pane | `wallet/crates/ofw-ui/src/event.rs`, `wallet/crates/ofw-ui/src/event_cx.rs`, `wallet/crates/ofw-ui/src/app_secure.rs`, `wallet/crates/ofw-ui/src/widgets/button.rs`, `wallet/crates/ofw-ui/src/widgets/dialog.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/sheet_view.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/label_details.rs`, `wallet/crates/ofw-ui/src/widgets/dialog/label_details_view.rs`, `wallet/crates/ofw-ui/src/widgets/mod.rs`, `wallet/crates/ofw-ui/src/lib.rs`, `wallet/crates/ofw-ui/tests/label_details.rs` |
| 9 | Split `SignerTile` layout and reveal modules, wire `Full label`/`Inspect label`, custom actions and `AppEffect::OpenLabelDetails`, add standalone `ofw-mac` tests and update module docs | `wallet/crates/ofw-ui/src/widgets/signer_tile.rs`, `wallet/crates/ofw-ui/src/widgets/signer_tile/info.rs`, `wallet/crates/ofw-ui/src/widgets/signer_tile/check.rs`, `wallet/crates/ofw-ui/src/widgets/signer_tile/layout.rs`, `wallet/crates/ofw-ui/src/widgets/signer_tile/paint.rs`, `wallet/crates/ofw-ui/src/widgets/signer_tile/reveal.rs`, `wallet/crates/ofw-ui/tests/signer_tile_names.rs`, `wallet/crates/ofw-ui/tests/label_details_access.rs`, `wallet/crates/ofw-mac/tests/a11y_reveal.rs`, `doc/modules/ofw-ui.md` |
