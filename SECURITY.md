# Security policy

AeroFiles is an MIT-licensed Windows file explorer based on [rustyfiles](https://github.com/gelenmedya/rustyfiles) (original copyright retained in [LICENSE](LICENSE)).

## Supported versions

Only the latest release gets security fixes. AeroFiles checks for updates on GitHub Releases (`Settings › About`) and, starting with `v0.7.0`, verifies `SHA256SUMS.txt` with an Ed25519 signature (`SHA256SUMS.txt.sig`) before applying an update.

| Version | Supported |
|---|---|
| Latest release | Yes |
| Anything older | No: update first |

## Reporting a vulnerability

Please report security problems **privately**, not in a public issue:

- **GitHub:** [Report a vulnerability](https://github.com/Isaac503WT/AeroFiles/security/advisories/new)
  (the repository's private security advisories). This is the preferred way.

Tell us what an attacker can do, on which version, and how to reproduce it (a proof of concept helps). A file manager touches many things that come from elsewhere: archives, folders from other users or the network, Git repositories, settings imports, Aero Rules definitions, other apps' Open / Save dialogs, AeroCloud remotes, and Ferry connections on the local network. Reports about any of them are welcome.

## What happens next

- We confirm the report and assess impact as soon as possible.
- Fixes are developed on a branch and shipped in the next release.
- The advisory is published once the fixed release is out, crediting you unless you prefer otherwise.

## Scope

In scope: the AeroFiles app for Windows (x64), its Open / Save dialog component, the Dock and desktop, DirectLook, Ferry, the archive and copy engines, Aero Rules, AeroCloud integration, and the updater. Out of scope: problems that need an attacker who already runs code as your user or as an administrator, and bugs in Windows itself (report those to Microsoft).
