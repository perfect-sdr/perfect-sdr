// SPDX-License-Identifier: MPL-2.0

//! Lets other programs use the radio through this one.
//!
//! Each [`Server`] is one way in: programs speak to it as to rigctld of Hamlib, to a Kenwood, to Ham Radio Deluxe, or
//! in lines of JSON. One more offers a serial port of this computer on the network. All of them meet in the [`Hub`]:
//! there the owner of the radio puts what the radio is doing ([`Hub::publish`]), and takes what the programs want
//! ([`Hub::take`]). This crate never touches the radio itself.
//!
//! # Transmitting
//!
//! Nothing here can switch transmitting on. A wish to key is refused unless the radio was published as allowed to
//! transmit, and the owner decides again when it takes the wish. The key belongs to the program that pressed it: it is
//! let go when that program ends its connection.

mod desk;
mod hrd;
mod hub;
mod kenwood;
mod modes;
mod plain;
mod port;
mod rigctld;
mod serial;
mod server;

pub use desk::{Desk, No, Vfo};
pub use hrd::PORT as HRD_PORT;
pub use hub::{Hub, Order, Radio, Wish};
pub use kenwood::Model;
pub use plain::PORT as PLAIN_PORT;
pub use rigctld::PORT as RIGCTLD_PORT;
pub use server::{About, Client, Passed, Port, Request, Server, Setup, Way};

/// The port of the Kenwood in the network. There is no usual one.
pub const KENWOOD_PORT: u16 = 7375;
/// The port HRD uses for its serial port server.
pub const SERIAL_PORT: u16 = 7806;
