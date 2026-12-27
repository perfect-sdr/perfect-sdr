// SPDX-License-Identifier: MPL-2.0

//! Stands in for the crate `aws-lc-rs`, which was made after `ring` and is used in the same way.
//!
//! `ts_tunnel`, a part of the crate `tailscale`, uses it for ChaCha20-Poly1305. The real one needs a C compiler and CMake for every
//! system the app is built for, and would be a second library for the same thing beside `ring`. This can go when `ts_tunnel` lets the
//! app choose.

pub use ring::*;
