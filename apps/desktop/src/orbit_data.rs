// SPDX-License-Identifier: MPL-2.0

//! Where the app keeps the orbits of satellites, and how it reaches the internet.

use std::path::PathBuf;

use perfect_sdr_orbit::Orbit;
use perfect_sdr_orbit_data as data;

pub use data::{Download, REFUSED, keep};

use crate::config;

pub fn folder() -> Option<PathBuf> {
    Some(config::folder()?.join(data::FOLDER))
}

/// The orbit of a satellite that was loaded last, and when that was in seconds since 1970.
pub fn kept(number: u64) -> Option<(Orbit, f64)> {
    data::read(&folder()?, number)
}

pub fn download(numbers: Vec<u64>) -> Download {
    Download::start(agent(), folder(), numbers)
}

/// What asks other computers for files. It says which program it is and nothing else.
pub fn agent() -> ureq::Agent {
    data::agent(env!("CARGO_PKG_VERSION"), proxy())
}

/// The one the system names, if any.
fn proxy() -> Option<ureq::Proxy> {
    // Tests reach only this computer, or each run would bother the servers of others.
    #[cfg(test)]
    return data::nowhere();
    #[cfg(not(test))]
    ureq::Proxy::try_from_env()
}
