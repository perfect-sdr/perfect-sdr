# Changes to ts_tls_util 0.8.1

A copy of [ts_tls_util](https://crates.io/crates/ts_tls_util) 0.8.1, a part of the crate `tailscale`, BSD 3-Clause License (`LICENSE`).
Changed for Perfect SDR:

- `ring` instead of `aws-lc-rs`, as everywhere else in the app. `aws-lc-rs` needs a C compiler and CMake for every system.
- The certificates that the system trusts instead of a list from Mozilla. So a Headscale server of your own can also have a certificate of
  your own.
- On Android the certificates come from its folders, as in `apps/desktop/src/orbit_data.rs`.
- The feature `insecure` is left out.

With a new version of `tailscale`: copy the new crate here and change it again, or drop this folder and the `[patch.crates-io]` entry if
it lets the app choose.
