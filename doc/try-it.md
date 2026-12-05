# Try it

OpenFROST is at an early stage. Keep every trial on signet, and never put real funds on an
OpenFROST signer.

## Today

- The root workspace's Rust tests run keygen, signatures, backups and restores against
  Frostsnap's own code, with no hardware.
- The desktop signer is a development signer in a terminal.
- Frostsnap hasn't merged OpenFROST's Signer Protocol, so the Frostsnap app doesn't open the
  parked laptop signer. The laptop signer's Rust tests pass against the serial code on OpenFROST's
  fork of the app. Nobody has run the laptop signer with an app built from the fork, or with real
  adapters.
- [The wallet README](../wallet/README.md) covers the wallet's foundation and its checks.

The phone signers, OpenFROST Wallet's signer support and Signer OS aren't ready to try.
[The roadmap](roadmap.md) tracks the work, and [compatibility.md](compatibility.md) lists what
works with Frostsnap.

## Tests

The tests need no hardware. You need Rust, and [setup.md](setup.md) lists the rest. Clone the
repository and run the tests.

```sh
git clone https://github.com/Open-FROST/openfrost
cd openfrost
cargo test --workspace
```

The first build takes a few minutes. `signer-core`'s tests run the signer against Frostsnap's own
code. The app's serial port manager, `UsbSerialManager`, checks the handshake. `frostsnap_core`'s
coordinator runs keygen, signatures, backups, restores and erases with the signer. The desktop and
laptop signers' tests also connect the app's `UsbSerialManager` to each signer. The laptop signer's
tests put every prompt on screen.

## Desktop

The desktop signer runs in a terminal. Make one with this command.

```sh
cargo run -p signer-desktop -- --new
```

The signer asks you to choose a device password and type it again. It then prints its serial port
and its device id, and waits for the app. The id below is short, but the signer prints all 66 hex
digits.

```text
Serial port for the app: /dev/ttys007
Signer 034d44fb…73b2 is waiting for the app.
```

The Frostsnap app can't reach the desktop signer, because the app opens only USB serial ports. The
desktop signer's port is a pseudo-terminal. The test `cargo test -p signer-desktop --test smoke`
drives the signer with the app's own serial code instead.

- Press Ctrl-C to stop the signer.
- Run `cargo run -p signer-desktop` to start the signer again.
- Run `cargo run -p signer-desktop -- --erase` to erase the signer.

The desktop signer is for development only. Every screen starts with the line "This is a
development signer. Never use it for real funds."

## App

Frostsnap hasn't merged OpenFROST's Signer Protocol
([frostsnap#696](https://github.com/frostsnap/frostsnap/pull/696)), so the Frostsnap app doesn't
open signers from other manufacturers. For a trial, build the app from branch
`third-party-signers` of `ostermayer/frostsnap`, which holds the code of the PR.

```sh
git clone --branch third-party-signers https://github.com/ostermayer/frostsnap
```

1. Follow `frostsnapp/README.md` in that checkout to build and run the app on Linux or macOS.
2. On Linux, open the app's settings and choose **USB device setup**.
3. Install the app's udev rules. One rule lets the app open a signer whose USB product string is
   `FROST Signer`.
4. For a signet wallet, turn on **Developer mode** in the app's settings.
5. In wallet creation, pick Signet in the **Network** choice.

## Signer

The parked laptop signer is the only OpenFROST signer with code for the app built from the fork.
Nobody has run the two together yet, so these steps set up the first signet trial.

1. Get a second computer and keep it offline.
2. Join it to the app's computer with two cross-wired USB-serial adapters.
3. Give the adapter on the app's side the USB product string `FROST Signer`.
4. Start the signer with `cargo run --release -p signer-laptop`.
5. Choose a device password.
6. Pick the port of the laptop's adapter on the home screen.

[The laptop signer's README](../crates/signer-laptop/README.md) covers the wiring, the adapters
and the steps that take the laptop offline. The signer's home screen says **The Frostsnap app is
connected** once the app acks the signer.

## Steps

These steps make a 2-of-3 wallet, with the laptop signer as one of its three signers, and sign a
payment. They describe what the code and its Rust tests expect. Nobody has run them with real
hardware yet.

1. **Connect.** Plug in the cable and open the app. The app lists the signer once the signer asks
   for a name or gives its saved name. Under the name, the app shows **OpenFROST Laptop Signer**
   with the badge **Unverified**. Only Frostsnap hardware passes Frostsnap's genuine check, so every
   signer from another manufacturer gets that badge.
2. **Name.** Start wallet creation in the app with two other signers, such as Frostsnap devices.
   Name the new signer. The signer shows the name while you type.
3. **Check.** The app and every signer show a check code. The laptop signer shows **Check the new
   wallet**, the wallet's name, how many signers must sign, and the code. Compare the code on the
   app and on every signer. If all the codes match, click **It matches** on the laptop. If any code
   differs, cancel.
4. **Backup.** The app asks each signer to show its backup. The signer asks you first, and then
   shows the share number and 25 words. Write down the words and confirm. The app can then ask you
   to enter the words on the signer, to check the backup.
5. **Address.** In the wallet, ask the app to check a receive address on the signer. The signer
   shows the address in groups of four, with its index. Compare the address with the app.
6. **Sign.** Send some signet coins to the wallet, then send a payment. Pick the laptop signer as
   one of the two signers. The signer shows every output's address and amount, marks change, and
   shows the fee and fee rate. It warns that the transaction isn't on mainnet. Click **Sign** on the
   laptop.

The message **This Frostsnap app doesn't support other signers yet. Update the app.** means that
the app doesn't come from the Signer Protocol branch.

## Problems

Report what you find in a GitHub issue on
[Open-FROST/openfrost](https://github.com/Open-FROST/openfrost/issues). Say which signer and which
operating system you used, and what each screen showed. Report a security problem as
[SECURITY.md](../SECURITY.md) explains, not in a public issue.
