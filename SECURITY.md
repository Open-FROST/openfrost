# Security

OpenFROST's signers hold shares of Bitcoin wallets, so a security problem in them can cost people
money. Please report one privately first, so it can be fixed before it is public.

## Reporting

Report a vulnerability through GitHub's private vulnerability reporting. Open the repository's
**Security** tab and choose **Report a vulnerability**, or go straight to
[the report form](https://github.com/Open-FROST/openfrost/security/advisories/new). Only the
maintainers see the report. Say which signer and which version you used, what an attacker could
do, and how to reproduce it.

A low-risk problem can go in a [public issue](https://github.com/Open-FROST/openfrost/issues). A
problem is low-risk when nobody can use it to steal funds, lock a user out, learn a share or a
device password, or make a signer act without its user's confirmation. If you aren't sure, report
it privately.

## Scope

These parts are in scope.

- **The signers.** The scope covers `signer-pi`, `signer-laptop` and `signer-desktop`. The desktop
  signer is for development only, but a flaw in it can show a flaw in the code it shares with the
  others.
- **signer-core.** The scope covers the protocol session, the flows, the sealed state directory and
  the device PRF.
- **The Pi setup files.** The scope covers everything in `pi/`, which turns Raspberry Pi OS into a
  signer, and `scripts/build-pi.sh`.

These parts belong to other projects.

- **Frostsnap.** The Frostsnap app, Frostsnap firmware and the frostsnap crates that OpenFROST
  depends on (`frostsnap_core`, `frostsnap_comms`, `frost_backup` and `frostsnap_coordinator`)
  follow [Frostsnap's security policy](https://github.com/frostsnap/frostsnap/blob/master/SECURITY.md).
  If a problem crosses both projects, report it to each.
- **Known limitations.** The limitations in [doc/roadmap.md](doc/roadmap.md#limitations) are known
  already. The main one is that a signer started from restored or copied state can reuse a nonce
  until [frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694) is fixed. A new way to
  reach one of them is still worth a report.
