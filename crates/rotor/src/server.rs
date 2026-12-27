// SPDX-License-Identifier: MPL-2.0

//! Lets other programs turn the antenna and see where it is, in the ways they already know.

use std::net::SocketAddr;

/// What another program speaks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Speaks {
    /// As rotctld of Hamlib, over TCP.
    Rotctld,
    /// As the UDP control of PstRotator.
    PstRotator,
}

/// What another program wants.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Order {
    Turn {
        azimuth: f64,
        elevation: Option<f64>,
    },
    Stop,
    Park,
}

/// What other programs are told about the antenna.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Seen {
    /// Compass direction and elevation. `None` if no rotator is connected.
    pub position: Option<(f64, f64)>,
    pub moving: bool,
}

/// Answers other programs until it is dropped.
pub struct Server {}

impl Server {
    /// With `others` it also answers other computers.
    pub fn start(_speaks: Speaks, _port: u16, _others: bool) -> Result<Self, String> {
        Err("Not there yet".into())
    }

    pub fn address(&self) -> SocketAddr {
        ([127, 0, 0, 1], 0).into()
    }

    /// Tells it where the antenna is. Meant to be called often.
    pub fn show(&self, _seen: Seen) {}

    /// The orders that came since the last call, the oldest first.
    pub fn orders(&self) -> Vec<Order> {
        Vec::new()
    }
}
