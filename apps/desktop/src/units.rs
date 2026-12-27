// SPDX-License-Identifier: MPL-2.0

//! Distances in the unit that the user chose. Everything is calculated and kept in km.

use std::cell::Cell;

/// The option, and its choices.
pub const DISTANCES: &str = "Distances";
pub const UNITS: [&str; 2] = ["km", "Miles"];
const MILE: f64 = 1.609_344;

thread_local! {
    static MILES: Cell<bool> = const { Cell::new(false) };
}

/// Follows the option.
pub fn choose(unit: &str) {
    MILES.set(unit == UNITS[1]);
}

/// The number in the chosen unit, and its name.
pub fn length(km: f64) -> (f64, &'static str) {
    match MILES.get() {
        true => (km / MILE, "mi"),
        false => (km, "km"),
    }
}

fn grouped(number: u32) -> String {
    match number / 1000 {
        0 => number.to_string(),
        thousands => format!("{thousands} {:03}", number % 1000),
    }
}

/// 12 345 km
pub fn exactly(km: f64) -> String {
    let (number, unit) = length(km);
    format!("{} {unit}", grouped(number.round() as u32))
}

/// 12 350 km, for what is not known better.
pub fn about(km: f64) -> String {
    let (number, unit) = length(km);
    format!("{} {unit}", grouped((number / 10.0).round() as u32 * 10))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_distances_in_both_units() {
        assert_eq!(
            (exactly(850.4), about(12_345.0)),
            ("850 km".into(), "12 350 km".into())
        );
        choose("Miles");
        assert_eq!(
            (exactly(1609.344), about(12_345.0)),
            ("1 000 mi".into(), "7 670 mi".into())
        );
        choose("km");
        assert_eq!(exactly(12_005.0), "12 005 km");
    }
}
