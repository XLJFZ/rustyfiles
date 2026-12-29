# Security policy

## Supported versions

Only the latest release gets security fixes. On Windows, open Settings › System › Updates › Check for updates.
For the Microsoft Store edition, check for updates in the Store.

| Version | Supported |
|---|---|
| Latest release | Yes |
| Anything older | No: update first |

## Reporting a vulnerability

Please report security problems **privately**, not in a public issue:

- **GitHub:** [Report a vulnerability](https://github.com/gelenmedya/rustyfiles/security/advisories/new)
  (the repository's private security advisories). This is the preferred way.

Tell us what an attacker can do, on which version, and how to reproduce it (a proof of concept
helps). A file manager touches many things that come from elsewhere: archives, folders from other
users or the network, Git repositories, settings imports, other apps' Open / Save dialogs, Ferry
connections on the local network. Reports about any of them are welcome.

## What happens next

- We confirm the report, usually within a day.
- We fix it on `main` and ship it in the next release, which for a real vulnerability is soon:
  past reports were fixed within one to two days.
- The advisory is published once the fixed release is out, crediting you unless you prefer
  otherwise.

## Scope

In scope: the rustyfiles app for Windows and macOS, its Open / Save dialog component, the Dock and
desktop, DirectLook, Ferry, the archive and copy engines, the updater, and the hyperdownload
add-on. Out of scope: problems that need an attacker who already runs code as your user or as an
administrator, and bugs in Windows or macOS themselves (report those to Microsoft or Apple).

Thanks to everyone who has reported problems privately so far, among them Ruchir317.
