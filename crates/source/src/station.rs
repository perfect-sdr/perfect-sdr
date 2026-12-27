// SPDX-License-Identifier: MPL-2.0

//! Addresses of remote stations: `station://host:port`. What is said there is in `crates/remote`.

use std::io;
use std::net::TcpStream;

use crate::address::{open, split};

pub const SCHEME: &str = "station://";
/// 73 and 88 are how radio amateurs say goodbye.
pub const DEFAULT_PORT: u16 = 7388;

pub fn is_address(address: &str) -> bool {
    without_scheme(address).is_some()
}

/// What follows `station://`, or nothing if it is another address.
pub fn without_scheme(address: &str) -> Option<&str> {
    let address = address.trim();
    let start = address.get(..SCHEME.len())?;
    let rest = &address[SCHEME.len()..];
    start
        .eq_ignore_ascii_case(SCHEME)
        .then(|| rest.strip_suffix('/').unwrap_or(rest))
}

/// Host and port of `station://host` or `station://host:port`.
pub fn parts(address: &str) -> io::Result<(String, u16)> {
    split(without_scheme(address).unwrap_or(address), DEFAULT_PORT)
}

/// Opens the line to a station.
pub fn dial(address: &str) -> io::Result<TcpStream> {
    let (host, port) = parts(address)?;
    open(&host, port)
}
