// SPDX-License-Identifier: MPL-2.0

//! A page for everybody: whoever opens it in a browser listens to a band of the station, each on a frequency of their own.
//!
//! It is off until the owner names a band in the settings. A visitor only listens. Visitors never move the band, other than between the bands of the page if the owner lets them, never
//! transmit, see nothing of the apps that use the station, and hear only what the owner has opened, see `ranges.rs`.
//!
//! - `server.rs` answers browsers.
//! - `crowd.rs` belongs to a radio and serves its visitors, in the thread of that radio.
//! - `decodes.rs` reads digital modes once for all visitors.
//! - `guard.rs` knows who is here, and whom the owner has blocked.
//! - `domain.rs` keeps the name of the page at the address of the home, and `certificate.rs` fetches its certificate.
//! - `labels.rs` reads the names of frequencies that the owner has written down.
//! - `morse.rs` does the same with Morse code.
//! - `statistics.rs` counts what is heard and when, never by whom.
//! - `events.rs` keeps places for a net or the members of a club, `hours.rs` reads their times, and `shifts.rs` changes the band
//!   by the clock.
//! - `choice.rs` lets visitors change the band of a radio, if the owner wants that.
//! - `letters.rs` has what visitors write to the owner.
//! - `stations.rs` asks other stations that the page shows too, such as those of a club.
//! - `peek.rs` is a look at a band for widgets on other websites, see `page/widget.js`.
//! - `picture.rs` makes the picture of the band once for all, and a small piece of it for each.
//! - `page` is what the browser gets. It loads nothing from anywhere else.

mod certificate;
pub(crate) mod choice;
pub(crate) mod crowd;
mod decodes;
mod domain;
mod events;
#[cfg(test)]
mod fake;
mod guard;
mod hours;
pub(crate) mod labels;
mod letters;
mod morse;
mod peek;
mod picture;
mod ranges;
mod server;
mod settings;
pub(crate) mod shifts;
mod signals;
mod stations;
mod statistics;

pub(crate) use ranges::Ranges;
pub(crate) use server::{Server, picture_kind};
pub(crate) use settings::start_in;
pub use settings::{Band, DEFAULT_PORT, Public};
