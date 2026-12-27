// SPDX-License-Identifier: MPL-2.0

//! Takes the place of `rtl_usb` on systems that give apps no access to USB devices, such as iPadOS.

use std::io;

use crate::Receiver;
use crate::devices::Stick;

pub fn list() -> Vec<Stick> {
    Vec::new()
}

pub fn connect(_address: &str) -> io::Result<Receiver> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "this device cannot use sticks on USB, only radios in the network",
    ))
}
