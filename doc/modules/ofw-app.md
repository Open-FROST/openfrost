# The wallet window

`ofw-app` draws the side-rail window from a `WalletSnapshot`. The library depends only on
[`ofw-ui`](ofw-ui.md). Its macOS example opens the normal fixture through [`ofw-mac`](ofw-mac.md).
No backend connects, no signer gets a request and no changes reach disk.

From `wallet/` on macOS, run the demo with

```sh
cargo run --offline --locked -p ofw-app --example demo
```

## Input and lifetime

`wallet(snapshot)` returns an `ofw_ui::App`. The snapshot owns the wallet name, threshold,
network, confirmed and unconfirmed satoshis, scan progress, signers, transactions and coins.
A signer's slot follows its position in the list. Times are fixed-width UTC strings.
The header shows the checked sum of both balances. The status bar reports the backend,
height while connected or syncing, and each signer's presence.

`fixtures::normal` has twelve transactions and eight unspent outputs. One payment is
waiting, one coin needs a label, one is frozen and one has a reused address.
`fixtures::empty` shows the first scan.
`fixtures::hostile` puts long labels, controls, bidirectional overrides, supply-limit amounts
and 1,001 rows into each table. All identifiers are synthetic.

`replace_snapshot` opens a new snapshot in the same window. The host applies its returned
effects. It starts again on Transactions and recounts unlabeled coins. This operation
discards selection and any local freeze changes. A live backend will need its own update path.

## Navigation and commands

The rail takes one Tab stop. Up and Down choose an entry. Home and End jump to the ends.
Enter or Space opens that page in the single main area. Send, Receive, Addresses, Signers
and Settings each show a short note until their views arrive.

Tab and Shift+Tab move between the rail, column headers, rows and enabled actions.
On a header, Left and Right choose a column. Enter sorts it and Alt+Left or Alt+Right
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

## Display and accessibility

The window keeps the original rows and sorts an index. Each input slot is a stable row key
for the life of that table. The selection and row actions follow that key through sorts.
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
at 960 by 600 and 840 by 460 logical points, at 1x and 2x. To refresh them after a
deliberate visual change, run

```sh
UPDATE_SCREENS=1 cargo test --offline --locked -p ofw-app --test screens
```

Inspect the changed images before accepting them.
