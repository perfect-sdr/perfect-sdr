// SPDX-License-Identifier: MPL-2.0

//! Who is on the air where: spots that other stations and automatic receivers share on the internet.
//!
//! [`Node`] stays connected to a DX cluster over telnet. [`web`] reads the answers of the services that are asked over
//! HTTP; asking them is left to the app. [`Spots`] keeps what is recent, one entry for each station on a band, and
//! [`Filter`] and [`Alarm`] pick out what somebody wants to see.
//!
//! Frequencies are in Hz, times are UTC in seconds since 1970.

mod bands;
mod filter;
mod line;
mod node;
mod spot;
mod spots;
pub mod web;

pub use bands::{BANDS, Band, band_at, guess_mode};
pub use filter::{Alarm, Filter, Kind};
pub use line::read_line;
pub use node::{Login, Node, State};
pub use spot::{Program, Source, Spot, is_call, reference_in};
pub use spots::Spots;
