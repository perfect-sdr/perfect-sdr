# Security

Please report security problems privately: open the
[Security tab](https://github.com/perfect-sdr/perfect-sdr/security) and choose "Report a vulnerability". Do not open a public issue.

Say what an attacker can do, how to reproduce it, and which commit you used. This is a spare-time project, so there is no
promised response time. Fixes come with the next release; older ones get none.

## What to know when you use it

- `rtl_tcp` has no login and no encryption. Use it only in a network you trust.
- The app reads data from radios and `rtl_tcp` servers. A crash or worse caused by such data is a security problem.
- The control interface for assistants (MCP) is off by default and listens only on this computer. While it is on, any program
  on the computer can control the app, unless you set a password. Other computers can only connect if you enter their addresses
  and a password. That connection is not encrypted, so use it only in a network you trust, or through a VPN. A way to control
  the app from a web page, from a computer that is not in the list, or without the password is a security problem.
- The error log and the error reports leave out passwords, the callsign, the place and the names of computers
  in the settings. A way to get one of them in there is a security problem. Reports are off by default.
- The app can replace itself with a newer release from this project on GitHub, only when you ask for it. It checks the checksum
  from GitHub's own answer and, once a version knows the key of the project, the [signature](docs/updates.md). A way to make it install anything else is a security problem.
