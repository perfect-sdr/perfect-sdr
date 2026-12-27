// SPDX-License-Identifier: MPL-2.0

//! Who is on the air where: spots that other stations and automatic receivers share on the internet.
//!
//! [`Node`] stays connected to a DX cluster over telnet. [`web`] reads the answers of the services that are asked over
//! HTTP; asking them is left to the app. [`Spots`] keeps what is recent, one entry for each station on a frequency.
//! [`Filter`] picks out what somebody wants to see and [`Rules`] what somebody wants to be told about, with the
//! [`Facts`] that the app knows. [`text`] keeps both in a file.
//!
//! Frequencies are in Hz, times are UTC in seconds since 1970.

mod alarm;
mod bands;
mod facts;
mod filter;
mod line;
mod node;
pub mod order;
mod spot;
mod spots;
pub mod text;
pub mod web;

pub use alarm::{Rule, Rules, Rung, Ways};
pub use bands::{BANDS, Band, band_at, guess_mode};
pub use facts::{Facts, Level, Member, Members, Place, Thing, Wants};
pub use filter::{Alarm, Filter, Kind, Pattern, ready};
pub use line::read_line;
pub use node::{Login, Node, State};
pub use spot::{Program, Source, Spot, is_call, reference_in};
pub use spots::Spots;
