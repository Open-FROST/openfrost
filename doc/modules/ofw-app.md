# The wallet window

`ofw-app` draws the side-rail window from a `WalletSnapshot`. It uses [`ofw-ui`](ofw-ui.md)
for the window and [`ofw-qr`](ofw-qr.md) for payment codes. Its macOS example opens the
normal fixture through [`ofw-mac`](ofw-mac.md). No backend connects, no signer gets a
request and the app saves no wallet changes. Copy sends text to the system clipboard.

From `wallet/` on macOS, run the demo with

```sh
cargo run --offline --locked -p ofw-app --example demo
```

## Input and lifetime

Use fake data only. Every ordinary text field, including the column width editor,
registers [the wallet's key check](ofw-wallet.md#secrets-in-memory) and its decoders.
The field checks the complete proposed value, including percent escapes in payment
links and JSON escapes in BIP-329 records. This covers typing, paste, composition,
accessibility and programmatic assignment. A refusal cancels composition, preserves
the last committed text and displays and announces `Private key refused.`
A refused edit cannot become a draft, label, note or clipboard selection.
The check cannot erase earlier accepted fragments, another app's clipboard or OS buffers.

The input limit allows four bytes per scalar in the largest field, including its
overflow sentinel. Larger edits get `Text too long.` Each form still enforces its
own limits. Public request, payment and review methods check their own arguments
because callers can bypass the window. An oversized argument produces the relevant
label, address, amount or fee rate error. Review and `Draft::fresh` recheck all
destinations, amounts and the rate because a caller can edit them after construction.
A detected key in any bounded field takes priority over another field’s length
or format error. The window also screens the backend host before
the snapshot can supply it to either the form or the pin viewer.

`wallet(snapshot)` returns an `ofw_ui::App`. The snapshot owns the wallet name, threshold,
network, confirmed and unconfirmed satoshis, scan progress, settings, signers,
transactions, coins and issuance history.
Each signer has a stable device ID and a one-based slot. The window sorts by slot.
A repeated slot, repeated device or slot zero blocks signer selection and card export.
The remaining distinct entries stay available for inspection. Card IDs follow devices
across slot changes. Transaction times are fixed-width UTC strings.

The header checks the confirmed and unconfirmed amounts separately against the coins.
Every outpoint must parse under the same rules used for funding. A repeated
outpoint makes the balance invalid, even if the two rows have
different confirmation counts or use different hex case. So does a mismatch,
overflow or total above the supply cap.
The simulation checks the resulting coins against the expected debit. A balance that
was invalid stays invalid after a debit.
The header shows a network badge on test networks. The status bar reports the backend, height
while connected or syncing, each signer's presence and the snapshot's `nostr_waiting`
count. Snapshot records redact their fields in debug output.

`fixtures::normal` has twelve transactions and eight unspent outputs. One payment is
waiting, one coin needs a label, one is frozen and one has a reused address.
Two requests are open. Three of the eight coins are change. Desk connects over USB,
Vault uses QR and Phone has a pending Nostr request.
`fixtures::empty` shows the first scan with no paired signers.
`fixtures::hostile` puts long labels, controls, bidirectional overrides, supply-limit amounts
and 1,001 rows into Transactions and Coins. It adds two open requests, signer names at
both length limits, a file signer and a long device model. Its Settings use a sample
Electrum pin. The other fixtures use Bitcoin Core. All identifiers are synthetic.

`replace_snapshot` refreshes the same demo wallet in its window. The host applies its returned
effects. Settings, Signers and signet Send stay open. Other pages return to Transactions.
The three pages that stay open keep the highlighted rail destination separately from the
current page. Unsigned drafts and their reuse checks survive signet refreshes on every page.
Refresh recounts unlabeled coins and discards table selections and local freezes.
The window merges the two histories, keeps retirements and fills missing request
metadata from either copy. If distinct requests claim one index, the row stays disputed.
Open a separate window for a different wallet.

## Navigation and commands

The rail takes one Tab stop. Up and Down choose an entry. Home and End jump to the ends.
Enter or Space opens that page in the single main area. Release the key before activating
another button, even if the first press moved focus. Settings opens a list of five sections.

F6 cycles through the rail, header, content and status bar. Shift+F6 reverses direction.
The cycle skips hidden controls. Returning to the content restores the last focused stop
if it still exists, including after Tab or an accessibility action. Command-comma
opens Settings. A menu or dialog keeps focus until dismissed. A click outside a row menu
closes it and returns focus to the table. Click again to activate a different control.

Tab and Shift+Tab move between controls. In the header, **Name** opens the full escaped
wallet name in pages of up to 1,000 scalars. **Code points** shows the original values in
`U+` notation. Use Next and Previous to change pages. Escape returns to Name.

Click the status bar, press Enter or Space there, or invoke its accessibility press action.
The dialog shows sync progress and the Nostr count. Choose **Backend** or a signer slot to
inspect its full name and code points. The status bar can shorten the backend name to
keep the main area usable. Each page lists up to four entries. A signer entry shows its slot and presence.

On a column header, Left and Right choose a column. Home and End reach the outer columns.
Enter sorts when available. Option+Left and Option+Right change width. Menu, Shift+F10
or the **Set column width** accessibility action opens the numeric editor. Apply, Cancel
and Escape return to the headers. In the body, arrows, Home, End, Page Up and Page Down
move through the logical rows. Space selects the current row. Enter or an accessibility
press on a Transactions, Coins or Addresses row opens its full label and code points.
An oversized Amount column opens at its right edge. Shift+Left and Shift+Right pan
within an oversized column while the headers have focus.

- Transactions shows the date, label, signed balance change and confirmations.
  Transactions and Coins show a clock and `Waiting` until the first confirmation,
  then a check, `Confirmed` and the count. Missing transaction labels read `No label`.
- Coins shows the address label, value, confirmations and freeze status. An unlabeled coin
  shows `Needs a label`. The alert on the Coins entry includes the count in its spoken name.
  Whitespace and hidden controls alone never satisfy the label requirement. Display
  escaping keeps its own copy of the original text.
- Coins and Addresses show `Address reused` in amber. The snapshot supplies the reason
  from the full history, including spent outputs. Screen readers distinguish independent
  payments from multiple outputs of one transaction. A frozen coin keeps its warning.
- Select one coin to see its outpoint. The footer keeps the output index visible and
  shortens the middle of the txid when needed. **ID** opens the same validated identifier in the
  paged reader. Both views show `Invalid outpoint` for a malformed identifier.
  Tab to Freeze or Unfreeze and press Enter. Right-click, Menu or Shift+F10
  opens the row menu. The keyboard selects the active row if it was unselected.
  Changing the selection cancels a held button press, including on **Reopen request**.
  A freeze command also checks that the selected coin still has the expected freeze state.
  Local freezes survive page changes.

## Settings

Press Command-comma or choose **Settings** in the rail. Press F6 twice from the rail
to reach **Backend**. Tab to a section and press Space. **All settings** returns focus
to that section's button. Page Up and Page Down scroll long sections.
The inspectors use the same escaped text, code points and paging controls as **Name**.

- **Backend** starts with the fixture's endpoint. Bitcoin Core offers cookie or RPC
  user authentication. Electrum offers TLS. **Saved pin** shows the original host,
  port, date and SHA-256 certificate fingerprint. Editing the fields never moves the pin.
  **Check settings** accepts a DNS name in ASCII or a literal IP address and a decimal
  port from 1 to 65535. Enter IPv6 addresses without brackets. The form asks for no
  credentials. Protocol, authentication and TLS changes keep any active field error.
  No host lookup or connection occurs. Leaving Backend discards the edits.
- **Wallet** shows the name, threshold, network and birthday height. Both **Export
  wallet card** and **Export descriptor** first warn that anyone with the file can see
  every address and payment. Cancel has focus. **Show text** opens a read-only preview.
  The signet example uses a public BIP-86 test account. It cannot recover the demo's
  synthetic addresses. Invalid card fields and other networks give an export error.
- **Unlock** lists ways to unlock local data. Any one slot suffices. A slot needs
  every factor listed under it. The sample has OS keychain, Touch ID, and a password
  paired with a security key. Signers retain the shares. Add, Replace and Remove
  explain the phase 2 rules and leave the keychain alone.
- **Display** shows the current text size and motion settings. Both are read-only.
- **About** opens the version, MIT license and Inter's SIL Open Font License 1.1.
  The license text is built into the app.

A snapshot refresh keeps focus and the active section. It preserves edits and marked
text in unchanged forms. Changing an endpoint resets that form. Changing the network
discards a pending label preview. A changed export source closes the old inspector
or warning. When that removes the opener, the window can focus its replacement.
A signer's presence alone leaves the public card unchanged. When an inspector
stays open, the header and status bar keep using its action queue.

### Preview labels

In Wallet choose **Import labels**. Paste only fake BIP-329 JSON Lines, up to 16,384
characters and 128 lines. **Preview import** checks each nonblank line with
[`ofw-wallet`](ofw-wallet.md) for the snapshot network. The preview lists refusals by
line number, including unknown types. It merges accepted records into a temporary
store in order. The count includes distinct labels left after replacements and clears.
Spendability flags alone do not count. Oversize batches are refused in full.

**Edit text** returns to the paste. **Back to wallet** discards it. Nothing changes
in the label store, issuance history or coins. **Export labels** shows the current
transaction, address and output labels and output spendability as escaped JSON Lines.
If a label cannot be represented, the window reports how many were skipped.
**Skipped labels** lists their transaction or coin positions or address indexes.
**Show valid labels** opens the remaining export. Neither choice edits the wallet.
All exports stay in read-only inspectors. The demo writes no files.

## Send and simulated signing

Use the normal signet fixture. Open **Send**, choose **Fill example**, then **Review**.
Review starts on the heading. Tab to **Payment details** to open exact amounts, recipient and change addresses, input identifiers
and available labels. Choose an address and **Read as character groups** to hear groups
of four. The full address supports character navigation. The diagram shows the inputs,
fee, outputs and change. Page Up and Page Down move half a page so a clipped amount
can appear in full. In VoiceOver, use **Scroll to visible** on a diagram section
or individual output. Enter a private transaction label of up to 80 characters.
Each recipient takes this label. Change takes `Change: <label>`. A missing input label
gets an optional field. Leave it empty or give it a visible label of up to 80 characters
before saving or choosing signers. A newer coin label takes precedence over a saved note.

Press **Choose signers**. Up and Down move by slot. Use Space to select two cards.
The picker shows the slot, device manufacturer, model and check status so even
identical nicknames are distinct. Holding Space while leaving a field cannot
select a signer. Each toggle needs a fresh press.
**Start demo** needs exactly the wallet threshold. If you picked Desk and Phone,
choose **Sign as 1**, then Tab to **Sign as 3**. Each response is announced.
Focus stays on the signed slot. Tab to the next action, including **Broadcast**.
The steps for USB, QR, files and Nostr are simulations. The cards and
the status bar say `Demo: no signer was asked`. Click the status bar for sync details.

At **Ready to broadcast**, choose **Broadcast**. A failed final check returns to editing
and asks for a new review. On success the window reports that nothing was
broadcast. It adds a synthetic waiting transaction, removes the spent coins, records
wallet outputs as unconfirmed and updates the balance and Coins badge. A payment to
a fresh address of this wallet reduces its balance by the fee alone. No keys, PSBTs,
transport or network access take part. The VoiceOver walkthrough remains a manual check.

### Editing and funding

- Enter a signet destination and whole satoshis, or paste a `bitcoin:` link. The
  [wallet parser](ofw-wallet.md) checks the link and network. A typed amount must
  match the link amount, including when replacing an unavailable address. A conflicting
  amount or **Send max** blocks that replacement. Link metadata cannot supply the private
  transaction label.
  **Add recipient** adds another output. **Send max** applies to one recipient without
  a link amount. The rate is whole satoshis per virtual byte.
- [Coin selection](ofw-select.md) calculates the fee and change. Automatic selection
  uses confirmed, unfrozen coins. **Coin control** also permits unconfirmed inputs.
  On refresh, focus follows the outpoint and action even if the rows move.
  Uppercase and lowercase hex digits identify the same transaction.
  The window normalizes valid outpoints when a snapshot arrives. Two spellings
  in a manual selection pick one coin. Duplicate coin rows block funding.
  An open inspection stays while the outpoint and inspected value still match.
  **Unfreeze and pick** explicitly unfreezes a coin. **Automatic** drops manual picks.
  If a picked input freezes again, choose **Unfreeze** to keep the pick or **Remove**
  to drop the pick. Send and Coin control both show a funding shortfall at the top.
- Review reserves change once for the draft. A refresh checks the existing reservation
  without allocating change. After a conflict, the next explicit review can reserve a
  replacement. **Save draft** keeps the unsigned payment
  and labels in memory. **Resume draft** also saves any unfinished payment you leave.
  **Cancel draft** burns its reservations. Leaving Send after a simulated signature
  discards that signed draft. An unsigned draft returns to editing.
- A wallet address outside the draft's own reservations cannot be a recipient.
  **Use a new address** passes the current coins to `Draft::fresh(index, book, coins)`.
  The draft tries the replacement on a copy of the address book. It checks
  the new script's dust limit, the original link amount and the full payment
  plan, including coin selection, fees and change availability. Only the
  address being replaced may have an ownership conflict. A refusal consumes
  no address. On success only the new receive reservation takes effect.
  Unchanged fields keep their draft buffers. Replacing or dropping a recipient
  wipes its old address or payment link and amount. Send checks the current
  destination again when you press **Use a new address**.
  If the new address receives a payment, the review expires. An external address paid
  before, repeated in the outputs or present in another open draft triggers a warning.
  Choose **Edit payment** or **Continue**. The window remembers paid destinations
  by output script. It cannot infer payees from historical net amounts alone.
  Fixtures can supply prior destinations through `Issuance::record_payee`.
  The demo offers no replacements or child fee bumps.
- Finish editing all marked text before pressing a Send button. Only **Cancel draft**
  works during composition. A mouse press on another button leaves the mark, its text
  and the focus in the field. After you commit or cancel the edit, press the button
  again. A refused commit preserves the field's original text and selection.
  Leaving the page or losing a review keeps committed fields in an
  unsigned draft. A payment or refresh that invalidates an inspector closes it.
- An ordinary refresh on Send preserves the active field, composing text, inspection
  and signer progress. A changed review or a change of signing participants invalidates
  the approval. Changes to presence or health check dates keep partial signatures
  intact. An incoming snapshot supplies the transaction and coin lists again.
  The window retains issued indexes and paid destinations even when that snapshot
  predates the simulation.
  Synthetic transaction IDs keep moving down across refreshes and skip retained IDs
  and outpoints, including those in saved drafts.

### Send warnings

After a failed check, Send shows the first problem with the committed draft,
coins, picks, fee rate or signers. `Draft::problem` checks funding without
reserving change. Corrections reveal the next problem. A successful check,
reset, save or resume ends these warnings. **Coin control** shows only
general warnings. **Payment details** hides warnings until you return.

An answer takes priority. `Finish editing the field first.` stays until all
marks end. An expired review or address exhaustion message lasts until the
next press or committed edit, also if you leave Send and return. Send announces a warning on a press. A refresh
announces a new or changed validation warning once, politely. Send skips this
announcement while you type or when a warning clears.

### Send focus and identity

On signet, every Send page starts with a heading that takes focus. After a press, focus goes
to the field with the warning, then to the next stop of the command, then to the
heading beside a general warning. Otherwise it stays, or goes to the heading if the
stop has gone. A refresh or an edit never moves focus from a stop that is still on
the page. If the stop has gone, focus goes to the heading, so Enter cannot run a
command by accident. Such a change also keeps the scroll position and the page of
the diagram.

A button keeps its ID while it means the same action on the same recipient, saved
draft or coin. **Remove**, **Use a new address** and **Resume draft** follow their item
when positions change. Their IDs retire with the item. **Pick** and **Unfreeze and
pick** have separate IDs. The IDs of **Unfreeze** and **Unfreeze and pick** also change
when a refresh freezes or unfreezes the coin. Only a refresh can freeze a coin while Coin
control is open, so an old press cannot unfreeze it.
Cancelling, saving, resuming or broadcasting a payment starts new IDs for all buttons
except **Resume draft**.

## Signers

Open Signers from the rail. **Add signer** is the first control. Each card shows the
signer's name, manufacturer and model, manufacturer badge, next step and backup status.
The card and Details distinguish `No backup report`, `Backup confirmed`,
`Backup not confirmed` and `Possible backup rollback`. A negative report after a
confirmation raises the rollback warning. A missing report or absent device preserves
that history. The window tracks confirmations by device ID across slot changes and
renames. The status bar uses the same slots and presence states.

| Card | Status bar |
| --- | --- |
| Ready | Here |
| Plug in, Scan its code, Open a file or Offline | Offline |
| Waiting or Asked over Nostr | Waiting |

Tab to **Details** on a card and press Enter. Focus brings the whole card into view.
The first page lists the slot, transport, name, manufacturer and model. Choose **Next**
for backup status, the manufacturer check and the last health check. A `Checked` badge
has a scope and date. A phone check can appear under `Not checked`. It leaves the
manufacturer badge unchanged.

A valid signer name has 1 to 14 printable ASCII bytes and no outer spaces.
Malformed names show as `Invalid name` on the card. **Inspect name** still opens the
original input as escaped text or code points. Each device field with a preview has
its own inspector. **Back** returns to that details page. Page Up and Page Down scroll
long text. Escape closes the dialog and returns to the card.

During a refresh the focused **Details** button follows its slot. An unchanged
inspection keeps its page and focus, even if another signer leaves. A presence change
updates the card and status bar without interrupting a check. Changed device details
close the stale dialog. If the focused slot disappears, focus moves to **Add signer**.
A held press cannot transfer to another card.

**Add signer**, **Health check** and **Check an address** explain the phase 3 device
flows. The demo uses fixture evidence and performs no pairing, verification or signing.

## Receive and Addresses

Use these screens only with the signet fixtures. The demo has no signing keys. Never send
funds to a demo address. Other networks cannot display the signet requests or addresses.

Enter a private payment label of up to 80 characters. **Use** fills the field from a recent
label.
The request number identifies each choice. **Read** opens the full label and its code
points. The payment screen also offers **Read label**.
Finish composing text before submitting. Whitespace, hidden characters and marks without
a base cannot supply a label. If the label is invalid or the demo has run out of addresses,
the form links the error message to the field, announces it and uses the error colour. An unfinished edit reserves no address.
Choose **Create request** to reserve the next receive index, even for the same label.
Choose a row under **Open requests** and press Enter or choose **Reopen request** to see
that request's original address. The request number is one more than its receive index.

The QR code contains only `bitcoin:<address>`. The code has a white border four modules
wide. The screen shows the address in groups of four. **Read as character groups** speaks it
that way. **Copy full receiving address** copies the address without spaces or the URI prefix.
Use this address for one payment. This warning appears beside the payment code when the
request opens and describes the Copy button to assistive technology.

- `mark_paid(&mut app, index)` simulates the first sighting of a payment. Apply the returned
  effects. The open screen says `Payment detected` and removes the code and Copy together.
  `confirm_payment` changes the message to `Payment received`. It can also be the first
  notification. Neither operation creates a new request. Payment updates change the
  affected rows in place. Unrelated edits, selections and the current lookup stay intact.
  Focus moves to **New request** only when Copy or Read as character groups disappears
  under focus. If **Reopen request** becomes disabled while focused, focus returns to
  the open requests table. Text size changes keep the same action focused and never
  repeat the payment announcement.
- **New request** returns to the label form. Unpaid requests stay on the list.
  A paid request never returns, even after a repeat notification or an older snapshot.
- Addresses lists receive and change indexes separately. Each row shows a shortened address,
  a label and `Open request`, `Reserved`, `Used`, `Address reused` or `Disputed`. The accessible
  value holds the complete address. Right-click or press Shift+F10 for grouped speech or
  **Inspect address**. The read-only inspector supports character navigation on both chains.
- Use a retired address only for lookup. Used and reused rows offer **Copy used address**.
  A warning explains that reuse links payments and puts more funds under the same exposed key.
  Cancel has initial focus. Only explicit confirmation copies the raw address. This table has
  no payment code, payment link or Share action. An incoming payment leaves a pending
  lookup warning focused on its original address. A dismissed confirmation cannot copy.

### Issuance in the demo

`WalletSnapshot::issuance` holds append-only records on two chains. Each `Address` has an
index, address text, state, optional request id and label, and a confirmation flag.
`highest_issued` reads the last index of the chosen chain. `Issuance::open` reserves a new
index before returning the request. `reopen` and `payment_uri` require an open request id.
A request id carries the index and a process-wide serial. Clones retain issued ids.
Independent changes to a clone allocate distinct ids. A dispute permanently clears
both the label and request id and suppresses payment links, codes and copying.
A payment observation without an owner can fill a reserved row. Distinct ownership
claims dispute it. A spent coin cannot put a label back on a disputed row.
Recording a prior payment retires a matching wallet address on either chain. Future
issuance skips the paid index when it reaches it.
Repeat notifications for an index represent one payment. The fixtures supply the reasons for reuse.

The demo has 1,024 receive addresses and 128 change addresses. Each chain stops at
its own limit. Reserved rows include burned draft indexes. All records live in one window.
Closing it loses local requests and retirements. A wallet engine will need durable issuance and payment history.

## Display and accessibility

Transactions use the full txid and coins use the full outpoint. The grid maps these
identifiers to 64-bit keys and resolves collisions in identifier order. Addresses use
the chain and index. Open requests use the receive index. The caller supplies unique
identifiers. These keys let selection and row actions follow the record through sorts.
The footer reads one selected key without copying a multiple selection.
Changing a freeze flag advances the revision so cached cell text follows the change.
The grid, header and status bar receive original names and labels. The widgets show a
lozenge for unsafe characters and give speech an escaped token for each character.

Amounts use integer satoshis throughout. Send applies the same supply cap to coin
control, payment details and fees. An out-of-range amount has no numeric speech value. The tables show exact BTC text with eight decimal
places. Each valid amount also supplies a signed integer to the accessibility tree. A column
too narrow for the amount shows an ellipsis alone. A clip across any edge of the digits
hides the amount. The tree retains the full value.

The tables measure the widest formatted amount and confirmation count in the snapshot.
At larger text sizes the tables keep their measured column widths. Scroll horizontally
or move focus between headers to see the remaining columns. The label column uses spare
space until manually resized. Receive scrolls vertically to follow keyboard focus.
The detail scrolls to its measured height. At large sizes, the single-use warning and
Copy share a row with the code. The address and other controls follow below it. The code
only paints whole. Page Up and Page Down scroll when a child leaves the key unused.

## Headless checks

`tests/window/private/edits.rs` exercises split edits, paste, IME replacement and
commit, accessibility, programmatic assignment and both escape formats. It checks
the last accepted value, the error, Copy, marked text, debug output and the tree.
Send tests check that ending a mark never runs a previous command.
They compare the reviewed amount with the field after a paste. On macOS,
they also drive the Edit menu through the input method and sync the native mark
between a mouse press and its release.

Run `cargo test --offline --locked -p ofw-app` from `wallet/`. The tests check fixture
totals, keyboard and pointer commands, row identity, accessibility actions and the
published tree. Every PNG in `tests/screens/` has a JSON tree. Tests number nodes in
publication order, retain their links, clear transient events and reset the revision.
They cover every rail entry on all three fixtures at 960 by 600 and 840 by 460 logical
points, at 1x and 2x. Every case runs at 100% and 200% text with both motion settings.
Static screens share their PNG and tree across motion settings. Display has a separate
pair for reduced motion. Settings covers each section, the saved Electrum pin, both
export warnings and a label preview with refusals. The tests check focus
and warning bounds, including the open request, receipt, copy warning, width editor and
name inspectors. The Signers cases include the focused backup warning, both Details
pages, a phone check, pairing and a device model in both inspector modes. Send covers
compose, coin control, a refusal, reuse, review, selection, signing, readiness and the
local receipt. A keyboard test completes the signing walkthrough at both text sizes.
Tests decode the rendered QR at 1x, 1.5x and 2x and check the exact URI. Refresh both
files after a deliberate change with

```sh
UPDATE_SCREENS=1 cargo test --offline --locked -p ofw-app --test screens
```

Inspect the changed images and trees before accepting them.
