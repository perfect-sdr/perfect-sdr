// SPDX-License-Identifier: MPL-2.0

//! Sample rates that the app can use, made of those that a receiver has.

use crate::Rate;

/// The filters of the app divide by this, and no lower rate leaves room for broadcast stations.
const STEP: u32 = 240_000;
const LOWEST: u32 = 480_000;
const HIGHEST: u32 = 2_400_000;

/// A rate of the receiver and what is made of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Offer {
    /// Samples per second as they arrive.
    pub given: u32,
    pub made: u32,
    /// How much of the band is received well.
    pub width: u32,
}

/// Lowest first. `part` is how much of its rate the receiver receives well. Of several rates that lead to the same
/// one, the highest is used.
pub(crate) fn offers(given: &[u32], part: f64) -> Vec<Offer> {
    let mut given = given.to_vec();
    given.sort_unstable_by_key(|rate| std::cmp::Reverse(*rate));
    let mut all: Vec<Offer> = Vec::new();
    for given in given.into_iter().filter(|rate| *rate > 0) {
        let made = (f64::from(given) / f64::from(STEP)).round() * f64::from(STEP);
        let made = made.clamp(f64::from(LOWEST), f64::from(HIGHEST)) as u32;
        if all.iter().all(|o| o.made != made) {
            let width = (f64::from(given) * part) as u32;
            all.push(Offer {
                given,
                made,
                width: width.min(made),
            });
        }
    }
    all.reverse();
    all
}

/// For the description of the receiver.
pub(crate) fn rates(offers: &[Offer]) -> Vec<Rate> {
    let rate = |o: &Offer| Rate {
        rate: o.made,
        width: o.width,
    };
    offers.iter().map(rate).collect()
}

/// The highest one up to this rate, or the lowest one. There must be one.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub(crate) fn choose(offers: &[Offer], rate: u32) -> Offer {
    let fits = offers.iter().rev().find(|o| o.made <= rate);
    *fits.unwrap_or(&offers[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_rates_that_the_app_can_use() {
        let made = |given: &[u32]| {
            let all = offers(given, 0.9);
            all.iter().map(|o| (o.given, o.made)).collect::<Vec<_>>()
        };
        assert_eq!(
            made(&[768_000, 384_000, 192_000]),
            [(384_000, 480_000), (768_000, 720_000)]
        );
        assert_eq!(
            made(&[912_000, 456_000, 228_000]),
            [(456_000, 480_000), (912_000, 960_000)]
        );
        assert_eq!(made(&[48_000, 96_000, 0]), [(96_000, 480_000)]);
        assert_eq!(made(&[12_000]), [(12_000, 480_000)]);
        assert_eq!(made(&[20_000_000, 2_048_000]).len(), 2);
    }

    #[test]
    fn chooses_one_that_fits() {
        let all = offers(&[768_000, 384_000], 0.8);
        assert_eq!(choose(&all, 960_000).made, 720_000);
        assert_eq!(choose(&all, 500_000).made, 480_000);
        assert_eq!(choose(&all, 1).made, 480_000);
        assert_eq!(rates(&all)[0].width, 307_200);
        assert_eq!(rates(&all)[1].width, 614_400);
    }
}
