// SPDX-License-Identifier: MPL-2.0

//! Addresses of remote stations: `station://host:port`, with `?radio=NAME` behind it for another radio than the first one
//! there. What is said there is in `crates/remote`.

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

const RADIO: &str = "?radio=";

/// Divides an address into that of the station and the name of the radio there, which is empty for its first one.
pub fn divide(address: &str) -> (&str, &str) {
    let address = address.trim();
    match address.split_once(RADIO) {
        Some((station, radio)) => (station.strip_suffix('/').unwrap_or(station), radio),
        None => (address, ""),
    }
}

/// The address of a radio of this station.
pub fn with_radio(station: &str, radio: &str) -> String {
    let station = divide(station).0;
    match radio.is_empty() {
        true => station.into(),
        false => format!("{station}{RADIO}{radio}"),
    }
}

/// The name of a radio in addresses, made of the address it has at the station itself.
pub fn radio_name(address: &str) -> String {
    let allowed = |c: char| c.is_ascii_alphanumeric() || "-._".contains(c);
    let name = address.trim().chars();
    name.map(|c| if allowed(c) { c } else { '-' }).collect()
}

/// Host and port of `station://host` or `station://host:port`.
pub fn parts(address: &str) -> io::Result<(String, u16)> {
    let station = divide(address).0;
    split(without_scheme(station).unwrap_or(station), DEFAULT_PORT)
}

/// Opens the line to a station.
pub fn dial(address: &str) -> io::Result<TcpStream> {
    let (host, port) = parts(address)?;
    open(&host, port)
}
