# Security

davboard holds an access to a CalDAV account and serves a page on the
loopback address of the computer it runs on. What it promises about both is
in [ARCHITECTURE.md](ARCHITECTURE.md): §2 for the guards on the local server,
§7 for where the app password is kept. A way around one of those promises is
a vulnerability — for example:

- another website, or another origin in the same browser, reads or changes
  tasks through the local server;
- the app password reaches a file, a log, a command's output or the page;
- the sign-in hands the access to a server other than the one that was asked;
- a write changes or drops what the board does not own, without a conflict.

## Reporting

Report it privately, not in a public issue: on GitHub, the repository's
**Security** tab, **Report a vulnerability**. Where that is not offered, open
an issue that says only that you have something to report, and leave the
details out until you are asked for them in private.

Say what you did, what happened and which version it was (`davboard
--version`, or the commit).

## Supported versions

Fixes go into the newest version only.
