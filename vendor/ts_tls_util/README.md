# ts_tls_util

A small set of utility functions for establishing Transport Layer Security
(TLS) streams over existing transport-layer connections. Built on top of [`rustls`]
and [`tokio_rustls`] for use with [`tailscale`].

This crate is tailored for our needs, and is probably a poor fit for other use cases. If you're
looking for a general-purpose TLS crate, we recommend using [`rustls`] and/or [`tokio_rustls`]
directly, or [`native-tls`].

[`native-tls`]: https://docs.rs/native-tls/latest

[`rustls`]: https://docs.rs/rustls/latest

[`tailscale`]: https://docs.rs/tailscale/latest

## Root certificates

This copy uses the certificates that the operating system trusts, see `CHANGES.md`.
