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

`wallet(snapshot)` returns an `ofw_ui::App`. The snapshot owns the wallet name, threshold,
network, confirmed and unconfirmed satoshis, scan progress, signers, transactions, coins
and issuance history.
A signer's slot follows its position in the list. Times are fixed-width UTC strings.
The header shows the checked sum of both balances. The status bar reports the backend,
height while connected or syncing, and each signer's presence.

`fixtures::normal` has twelve transactions and eight unspent outputs. One payment is
waiting, one coin needs a label, one is frozen and one has a reused address.
Two requests are open. Three of the eight coins are change.
`fixtures::empty` shows the first scan.
`fixtures::hostile` puts long labels, controls, bidirectional overrides, supply-limit amounts
and 1,001 rows into Transactions and Coins. It adds two open requests. All identifiers
are synthetic.

`replace_snapshot` refreshes the same demo wallet in its window. The host applies its returned
effects. It starts again on Transactions and recounts unlabeled coins. This operation
discards selection and any local freeze changes. The window keeps existing request identities,
labels and retirements and takes new records and payments from the refresh. Open a separate
window for a different wallet.

## Navigation and commands

The rail takes one Tab stop. Up and Down choose an entry. Home and End jump to the ends.
Enter or Space opens that page in the single main area. Send, Signers and Settings each
show a short note until their views arrive.

Tab and Shift+Tab move between the rail, column headers, rows and enabled actions.
On a header, Left and Right choose a column. Enter sorts when available. Alt+Left or Alt+Right
changes its width. In the body, arrows, Home, End, Page Up and Page Down move through the
logical rows. Space selects the current row.

- Transactions shows the date, label, signed balance change and confirmations.
  A payment with no confirmations shows `Waiting`. Missing labels read `No label`.
- Coins shows the address label, value, confirmations and freeze status. An unlabeled coin
  shows `Needs a label`. The alert on the Coins entry includes the count in its spoken name.
- The address payment count covers the address's full history, including spent outputs. More than
  one payment shows `Address reused` in amber. Screen readers get the explanation
  “This address received more than one payment.” The warning stays when the coin is frozen.
- Select one coin to see its outpoint, then Tab to Freeze or Unfreeze and press Enter. Right-click or
  Shift+F10 opens the row menu. Escape closes it. A command applies only to the one
  selected coin and only if its freeze state still matches the command.
  Local freezes survive page changes.

## Receive and Addresses

Use these screens only with the signet fixtures. The demo has no signing keys. Never send
funds to a demo address. Other networks cannot display the signet requests or addresses.

Enter a private payment label of up to 80 characters. A recent label only fills the field.
Choose **Create request** to reserve the next receive index, even for the same label.
Choose a row under **Open requests** and press Enter or choose **Reopen request** to see
that request's original address. The request number is one more than its receive index.

The QR code contains only `bitcoin:<address>`. The code has a white border four modules
wide. The screen shows the address in groups of four. **Read as character groups** speaks it
that way. **Copy full receiving address** copies the address without spaces or the URI prefix.
Use this address for one payment.

- `mark_paid(&mut app, index)` simulates the first sighting of a payment. Apply the returned
  effects. The open screen says `Payment detected` and removes the code and Copy together.
  `confirm_payment` changes the message to `Payment received`. It can also be the first
  notification. Neither operation creates a new request.
- **New request** returns to the label form. Unpaid requests stay on the list.
  A paid request never returns, even after a repeat notification or an older snapshot.
- Addresses lists receive and change indexes separately. Each row shows a shortened address,
  a label and `Open request`, `Used` or `Address reused`. The accessible value holds the
  complete address. Right-click or press Shift+F10 for grouped speech.
- Use a retired address only to look up a payment. Its menu offers **Copy used address**.
  A warning explains that reuse links payments and puts more funds under the same exposed key.
  Cancel has initial focus. Only explicit confirmation copies the raw address. This table has
  no payment code, payment link or Share action.

### Issuance in the demo

`WalletSnapshot::issuance` holds append-only records on two chains. Each `Address` has an
index, address text, state, optional request id and label, and a confirmation flag.
`highest_issued` reads the last index of the chosen chain. `Issuance::open` reserves a new
index before returning the request. `reopen` and `payment_uri` require an open request id.
Repeat notifications for an index represent one payment. The fixtures supply reuse counts.

The demo has 1,148 receive addresses and four reserved change addresses. Issuance stops when
the receive pool runs out. All records live in one window. Closing it loses local requests
and retirements. A wallet engine will need durable issuance and payment history.

## Display and accessibility

Each input slot supplies a stable row key for the life of the table. Selection and row
actions follow that key through sorts.
Changing a freeze flag advances the revision so cached cell text follows the change.
The grid, header and status bar receive original names and labels. The widgets show a
lozenge for unsafe characters and give speech an escaped token for each character.

Amounts use integer satoshis throughout. The tables show exact BTC text with eight decimal
places. Each valid amount also supplies a signed integer to the accessibility tree. A column
too narrow for the amount shows an ellipsis alone. The tree retains the full value.

## Headless checks

Run `cargo test --offline --locked -p ofw-app` from `wallet/`. The tests check fixture
totals, keyboard and pointer commands, row identity, accessibility actions and the
published tree. The PNGs in `tests/screens/` cover every rail entry on all three fixtures
at 960 by 600 and 840 by 460 logical points, at 1x and 2x. They also cover the open request,
payment detection and the copy warning. Tests decode the rendered QR at 1x, 1.5x and 2x
and check the exact URI. To refresh the images after a deliberate visual change, run

```sh
UPDATE_SCREENS=1 cargo test --offline --locked -p ofw-app --test screens
```

Inspect the changed images before accepting them.
