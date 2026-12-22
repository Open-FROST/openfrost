# Glossary

Each term here has one meaning, and the other docs use the term only in that meaning.

**Assurance.** A signer's assurance level describes its hardware protection at rest. No level
protects an unsealed share from a compromised OS.

- **Strong.** A separate security chip holds the keys, such as StrongBox on Android or the Secure
  Enclave on iPhone.
- **Standard.** Only TrustZone, the phone's trusted execution environment, holds the keys. Most
  Android phones without StrongBox are Standard. A wallet should hold at most one Standard signer,
  because a skilled attacker with a lab has a realistic chance against TrustZone. Signer OS also
  shows Standard on a laptop without a TPM.

**Backup words.** A share's backup words are its share number and 25 words from the BIP39 word
list, written as `#2` followed by the words. They hold the share itself and two checksums. Backup
words restore one share onto a new signer. A full restore of a wallet needs the backups of *t* of
its shares. Frostsnap and OpenFROST use the same format, from the `frost_backup` crate.

**Device id.** A signer's device id is the public key of its long-term keypair, 33 bytes long.
Keygen encrypts the signer's share to this key. An erase gives the next signer a new device id.

**Device password.** A device password helps unlock a signer's sealed state. The current signers
need a device password at startup. The planned phone apps make the device password optional, as
an extra factor next to hardware protection and the phone PIN. It isn't part of any backup and
changes no keys. It differs from a BIP39 passphrase, which changes the keys derived from a seed.
To recover from a lost device password, restore the share from its backup words onto a new signer.

**Keygen.** Keygen is the step that creates a wallet's key. The wallet app and the signers each add
randomness, and each signer ends up with one share. No device ever holds the whole key.

**Keygen check.** The keygen check is a short code, such as `abcd ef01`, that the wallet app and
every signer show at the end of keygen. The code comes from the keygen session's hash. A code that
matches on the wallet app and on every signer shows that they all agree on the same key. The comparison
stops a bad wallet app from setting up a wallet that the app controls.

**Manufacturer.** A signer's manufacturer is the company or project whose firmware or software runs
on the signer. A signer names its manufacturer in its announcement, in the field named `maker`,
and the wallet app shows the manufacturer. Signers from one manufacturer share their firmware,
update signing key and supply chain. The [threat model](threat-model.md) therefore counts
both manufacturers and signers.

**Nonce.** A nonce is the one-time secret that a signer uses in a signature. A nonce used in two
different signatures gives away the share.

**Nonce stream.** A nonce stream is a numbered sequence of nonces that a signer makes before a
signature. The wallet app keeps the public half of each nonce. The signer keeps a seed and an index
for each stream in a nonce slot. A signer saves its slot to disk before a signature share leaves
the signer, and never goes back to an earlier index.

**Phone PIN.** The phone PIN authenticates the user to the phone's operating system and security
hardware. It is separate from OpenFROST's optional device password, and the user never enters it
on the signer app's keypad.

**Reference implementation.** A reference implementation is OpenFROST's own wallet app or signer.
It shows other manufacturers how to build on the open protocols. OpenFROST Wallet and the Android
and iPhone signers are reference implementations.

**Share.** A share is one signer's piece of the wallet's key. Any *t* shares can sign together,
and fewer than *t* shares can't sign at all.

**Signer.** A signer is a device or program that holds one share of a wallet. It shows its user
what it will do, and it acts only after the user confirms the action on the signer. Frostsnap
devices and OpenFROST's signers are signers.

**Signer Protocol.** The Signer Protocol is the set of messages and rules that a signer uses to
talk to a wallet app. [protocol.md](protocol.md) holds a copy of version 1 for USB signers.
Section 4 of that page also names OpenFROST's [version 2](protocol.md#signer-protocol-v2)
(`0x4f02`) extension for signer-owned nonce generations, whose full specification lands with the
release that adopts it.

**State directory.** A signer's state directory holds its device secret, shares, name and nonce
slots. In the current core, the device password seals everything except the `header`. The planned
phone apps add hardware protection to the seal. Never copy a state directory or restore old state,
because a rollback can reuse a nonce.

**Threshold.** The threshold is how many of a wallet's signers must sign, written *t* of *n*. A
2-of-3 wallet has three signers, and any two of them can sign.

**Wallet.** A wallet is one FROST key with its addresses and coins. Its shares live on its
signers.

**Wallet app.** A wallet app is a program that coordinates signers. It runs keygen with the
signers, builds transactions, collects signature shares and combines the shares into one
signature. It holds no share and can't sign alone. OpenFROST Wallet and the Frostsnap app are
wallet apps. Frostsnap's code and the Nostr spec call a wallet app a coordinator, and older docs
call it "the app".
