# Try it

## Parked

The Pi signer and egui laptop app are parked. Their code stays in the repository and still
builds and tests, but no more work is planned on these implementations and neither is recommended
for real funds. The laptop's planned return as [Signer OS](roadmap.md#signer-os) isn't built yet.
Keep every experiment on signet. The guides below remain for people who want to try the existing code.

## Today

The root workspace tests exercise keygen, signing, backup and restore against Frostsnap's own
code without hardware. The desktop signer is a terminal development harness. The retained Pi
and laptop experiments need the Frostsnap app built from the pinned protocol fork. The Pi hasn't
run on a board yet, and the laptop cable hasn't been tested with real adapters.
[The wallet README](../wallet/README.md) covers the wallet's current foundation and checks.

## Planned

[Android and iPhone signers](design/phone-signer.md) are the new reference design, sharing
`signer-core` and communicating with OpenFROST Wallet initially through animated QR codes.
Android comes first, then iOS, PSBT-style signing and the GrapheneOS setup program for supported
Pixels. Phone apps and wallet signing are not ready to try from this checkout. [The roadmap](roadmap.md) tracks the work.

## Tests

These tests need no hardware. Clone the repository and run the tests. You need Rust, and
[setup.md](setup.md) lists the rest.

```sh
git clone https://github.com/Open-FROST/openfrost
cd openfrost
cargo test --workspace
```

The first build takes a few minutes. `signer-core`'s tests run the signer against Frostsnap's own
code. The app's serial port manager (`UsbSerialManager`) checks the handshake, and
`frostsnap_core`'s coordinator runs keygen, signing, backups, restores and erasing with the signer.
The desktop and laptop signers' tests also connect the app's `UsbSerialManager` to each signer. The
Pi signer's tests drive its screens with a fake hand, and compare 16 of them with PNGs. The laptop
signer's tests put every prompt on screen.

## Desktop

The desktop signer runs in a terminal. Make one with this command.

```sh
cargo run -p signer-desktop -- --new
```

It asks you to choose a device password and type it again. Then it prints the serial port it
opened and its device id, and waits for the app. The id below is shortened, and the signer prints
all 66 hex digits.

```text
Serial port for the app: /dev/ttys007
Signer 034d44fb…73b2 is waiting for the app.
```

The Frostsnap app can't reach the desktop signer, because the app opens only USB serial ports, and
the desktop signer's port is a pseudo-terminal. The test `cargo test -p signer-desktop --test smoke`
drives it with the app's own serial code in its place. Press Ctrl-C to stop the signer. Run
`cargo run -p signer-desktop` to start it again, or `cargo run -p signer-desktop -- --erase` to
erase the signer. The desktop signer is for development only, and every screen starts with the line
"This is a development signer. Never use it for real funds."

## App

The released Frostsnap app doesn't support signers from other manufacturers yet. Build it from
branch `third-party-signers` of `ostermayer/frostsnap`, which is the code of the draft PR
[frostsnap#696](https://github.com/frostsnap/frostsnap/pull/696).

```sh
git clone --branch third-party-signers https://github.com/ostermayer/frostsnap
```

Then follow `frostsnapp/README.md` in that checkout to build and run the app on Linux or macOS.
On Linux, open the app's settings, choose **USB device setup**, and install its udev rules. One of
those rules lets the app open a signer whose USB product string is `FROST Signer`.

To make a signet wallet, turn on **Developer mode** in the app's settings. Wallet creation then
shows a **Network** choice, where you pick Signet.

## Signer

For a signet experiment, the forked app can reach either parked signer.

- **The laptop signer.** Run it on a second computer, kept offline, joined to the app's computer
  by two cross-wired USB-serial adapters. The adapter on the app's side must have the USB product
  string `FROST Signer`. [The laptop signer's README](../crates/signer-laptop/README.md) covers
  the wiring, the adapters and taking the laptop offline. Start it with
  `cargo run --release -p signer-laptop`, choose a device password, and pick the port of the
  laptop's adapter on the home screen.
- **The Raspberry Pi signer.** Set up a Raspberry Pi Zero 2 W with Adafruit's 1.3" TFT Bonnet as
  [pi-setup.md](pi-setup.md) explains, and plug it into the app's computer by USB.

The laptop signer's home screen says **The Frostsnap app is connected** once the app has acked the
signer. The Pi signer's screen says **Ready.** from the start.

## Steps

These steps make a 2-of-3 wallet with the signer as one of its three signers, and sign a payment.

1. **Connect.** Plug the signer in and open the app. The app lists the signer once the signer asks
   for a name or gives the one it has saved. Under its name, the app shows the signer's
   manufacturer and model, **OpenFROST Laptop Signer** or **OpenFROST Reference Signer**, with the
   badge **Unverified**. Every signer from another manufacturer carries that badge, because only
   Frostsnap hardware can pass Frostsnap's genuine check.
2. **Name.** Start wallet creation in the app with two other signers, such as Frostsnap devices,
   and name the new signer. While you type, the signer shows the name. The Pi shows **The app is
   naming this signer.**
3. **Check.** The app and every signer show a check code. The laptop signer shows
   **Check the new wallet**, the wallet's name, how many signers must sign, and the code. The Pi
   shows **New key** and the code. Compare the code on the app and on every signer. If they all
   match, confirm on the signer with **It matches** on the laptop, or by holding A on the Pi. If
   any code differs, cancel.
4. **Backup.** The app asks each signer to show its backup. The signer asks first. Then it shows
   the share number and 25 words. Write them down and confirm. The app can then ask you to enter
   the words on the signer to check the backup.
5. **Address.** In the wallet, ask the app to check a receive address on the signer. The signer
   shows the address in groups of four and its index. Compare it with the app.
6. **Sign.** Send some signet coins to the wallet, then send a payment. Pick the signer as one of
   the two that sign. The signer shows every output's address and amount, marks change, and shows
   the fee and fee rate. The laptop signer warns that the transaction isn't on mainnet, and the Pi
   names the network. Confirm with **Sign** on the laptop. On the Pi, scroll to the end of the
   screen, then hold A.

If the signer says **This Frostsnap app doesn't support other signers yet. Update the app.**, the
app it is plugged into isn't built from the Signer Protocol branch.

## Problems

Report what you find in a GitHub issue on
[Open-FROST/openfrost](https://github.com/Open-FROST/openfrost/issues). Say which signer and which
operating system you used, and what each screen showed. Report a security problem as
[SECURITY.md](../SECURITY.md) explains, not in a public issue.
