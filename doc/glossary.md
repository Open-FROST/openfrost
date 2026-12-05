# Glossary

Each term here has one meaning, and the other docs use it only in that meaning.

**App.** An app is a program. OpenFROST Wallet is the planned desktop coordinator, while the
Android and iPhone apps are signers. The retained serial guides use "the app" for the Frostsnap
coordinator. A coordinator runs keygen with signers, builds transactions, collects signature
shares and combines the shares into one signature. It holds no key share and cannot sign alone.

**Assurance.** A phone signer's assurance level describes its hardware protection at rest.
Strong means StrongBox on Android or the Secure Enclave on iPhone. Standard means TrustZone-only
Android. Neither level protects an unsealed share from a compromised OS.

**Backup words.** A share's backup words are its share number and 25 words from the BIP39 word
list, written as `#2` followed by the words. They hold the share itself and two checksums. Backup
words restore one share onto a new signer. A wallet needs *t* of its shares' backups to be
restored in full.

**Device id.** A signer's device id is the public key of its long-term keypair, 33 bytes long.
Keygen encrypts the signer's share to this key. Erasing a signer gives the signer that replaces it
a new device id.

**Device password.** A device password helps unlock a signer's sealed state. The retained Pi
and laptop signers require a device password at startup. The planned phone apps make the device
password optional, as an extra factor alongside hardware protection and the phone PIN. It isn't
part of any backup and changes no keys. It differs from a BIP39 passphrase, which changes the
keys derived from a seed. If a required device password is lost, restore the share from its
backup words onto a new signer.

**Phone PIN.** The phone PIN authenticates the user to the phone's operating system and security
hardware. It is separate from OpenFROST's optional device password and is never entered into the
signer app's keypad.

**Keygen.** Keygen is the step that creates a wallet's key. The app and the signers each add
randomness, and each signer ends up with one share. No device ever holds the whole key.

**Keygen check.** The keygen check is a short code, such as `abcd ef01`, that the app and every
signer show at the end of keygen. The code comes from the keygen session's hash. If it matches on
the app and on every signer, they all agreed on the same key. Comparing it stops a bad app from
setting up a wallet it controls.

**Manufacturer.** A signer's manufacturer is the company or project whose firmware or software runs
on the signer. A signer names its manufacturer in its announcement, in the field named `maker`, and
the app shows the manufacturer. Signers from one manufacturer share their firmware, update signing
key and supply chain, so the [threat model](threat-model.md) counts manufacturers as well as
signers.

**Nonce.** A nonce is the one-time secret a signer uses in a signature. A nonce used in two
different signatures gives away the share.

**Nonce stream.** A nonce stream is a numbered sequence of nonces that a signer makes ahead of
signing. The app keeps the public half of each nonce, and the signer keeps a seed and an index for
each stream in a nonce slot. A signer saves its slot to disk before a signature share leaves it,
and never goes back to an earlier index.

**Share.** A share is one signer's piece of the wallet's key. Any *t* shares can sign together,
and fewer than *t* shares can't sign at all.

**Signer.** A signer is a device or program that holds one share of a wallet. It shows its user
what it is about to do and acts only after the user confirms the action on the signer. Frostsnap
devices and OpenFROST's signers are signers.

**Signer Protocol.** The Signer Protocol is the set of messages and rules a signer uses to talk to
the app. [protocol.md](protocol.md) holds a copy of version 1.

**State directory.** A signer's state directory holds its device secret, shares, name and nonce
slots. In the current core, everything except the `header` is encrypted under the device password.
The planned phone apps add hardware protection to sealing. Never copy a state directory or
restore old state, because rollback can cause nonce reuse.

**Threshold.** The threshold is how many of a wallet's signers must sign, written *t* of *n*. A
2-of-3 wallet has three signers, and any two of them can sign.
