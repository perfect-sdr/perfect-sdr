// SPDX-License-Identifier: MPL-2.0

//! Receivers that are plugged into this computer.
//!
//! `usb` and `usb:SERIAL` are RTL-SDR sticks. The others name their kind: `usb:hackrf` is the first one, and
//! `usb:hackrf/SERIAL` a certain one.

use crate::rtl_usb;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use crate::{Receiver, airspy, airspyhf, hackrf, sdrplay, soapy};
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use std::io;

/// A receiver that is plugged in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stick {
    pub name: String,
    pub address: String,
}

/// A kind of receiver: what stands behind `usb:`, and what to do with it.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
struct Kind {
    name: &'static str,
    list: fn() -> Vec<Stick>,
    /// With what stands behind the `/`.
    connect: fn(Option<&str>) -> io::Result<Receiver>,
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
const KINDS: [Kind; 5] = [
    Kind {
        name: airspy::KIND,
        list: airspy::list,
        connect: airspy::connect,
    },
    Kind {
        name: airspyhf::KIND,
        list: airspyhf::list,
        connect: airspyhf::connect,
    },
    Kind {
        name: hackrf::KIND,
        list: hackrf::list,
        connect: hackrf::connect,
    },
    Kind {
        name: sdrplay::KIND,
        list: sdrplay::list,
        connect: sdrplay::connect,
    },
    Kind {
        name: soapy::KIND,
        list: soapy::list,
        connect: soapy::connect,
    },
];

/// What is plugged in, also what another program uses. RTL-SDR sticks come first.
pub fn list() -> Vec<Stick> {
    #[allow(unused_mut, reason = "phones have nothing to add")]
    let mut all = rtl_usb::list();
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    all.extend(KINDS.iter().flat_map(|kind| (kind.list)()));
    all
}

/// What kind of receiver an address means, and its range, also if it is not plugged in at the moment.
pub fn describe(address: &str) -> (&'static str, &'static str) {
    let rest = address.trim().strip_prefix("usb:").unwrap_or_default();
    match rest.split('/').next().unwrap_or_default() {
        "airspy" => ("Airspy", "24 to 1800 MHz"),
        "airspyhf" => ("Airspy HF+", "0.009 to 260 MHz"),
        "hackrf" => ("HackRF", "1 to 6000 MHz"),
        "sdrplay" => ("SDRplay", "0.001 to 2000 MHz"),
        "soapy" => ("SoapySDR radio", "Depends on the radio"),
        _ => ("RTL-SDR stick", "24 to 1766 MHz"),
    }
}

/// Whether an address means a receiver at this computer. Settings from another computer can contain one.
pub fn is_address(address: &str) -> bool {
    let address = address.trim();
    address == "usb" || address.starts_with("usb:")
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub(crate) fn connect(address: &str) -> io::Result<Receiver> {
    match kind(address) {
        Some((kind, wanted)) => (kind.connect)(wanted),
        None => rtl_usb::connect(address),
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
pub(crate) use rtl_usb::connect;

/// The kind of receiver and which of them is meant. `None` is an RTL-SDR stick.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn kind(address: &str) -> Option<(&'static Kind, Option<&str>)> {
    let rest = address.trim().strip_prefix("usb:")?;
    let (name, wanted) = match rest.split_once('/') {
        Some((name, wanted)) => (name, Some(wanted).filter(|w| !w.is_empty())),
        None => (rest, None),
    };
    let kind = KINDS.iter().find(|k| k.name == name)?;
    Some((kind, wanted))
}

#[cfg(all(
    test,
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_its_addresses() {
        fn found(address: &str) -> Option<(&str, Option<&str>)> {
            kind(address).map(|(kind, wanted)| (kind.name, wanted))
        }
        for address in ["usb", "usb:00000001", "usb:0001@1-2.3", "hackrf", ""] {
            assert_eq!(found(address), None, "{address}");
        }
        for name in KINDS.map(|k| k.name) {
            assert_eq!(found(&format!("usb:{name}")), Some((name, None)));
            assert_eq!(found(&format!(" usb:{name}/")), Some((name, None)));
            assert_eq!(found(&format!("usb:{name}/a/b")), Some((name, Some("a/b"))));
        }
        let mut names: Vec<_> = KINDS
            .iter()
            .map(|k| describe(&format!("usb:{}/1", k.name)).0)
            .collect();
        names.push(describe("usb:00000001").0);
        names.sort();
        names.dedup();
        assert_eq!(names.len(), KINDS.len() + 1, "each has its own name");
        assert!(is_address("usb:hackrf/1") && !is_address("hackrf:1234"));
    }
}
