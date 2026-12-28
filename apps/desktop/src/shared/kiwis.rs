// SPDX-License-Identifier: MPL-2.0

//! The public list of KiwiSDR receivers for shortwave.
//!
//! It is made of the list at kiwisdr.com every few minutes for maps of receivers. All values in it are texts. Each
//! KiwiSDR says how many programs it lets in beside the people with a browser; those that let none in are left out.

use perfect_sdr_engine::kiwi;
use perfect_sdr_orbit::Location;
use serde_json::Value;

use super::{Shared, plain};

pub const SOURCE: &str = "http://rx.linkfanel.net/kiwisdr_com.js";
/// What a KiwiSDR sends to a program, in Hz.
const WIDTH: f64 = 12e3;
/// Most names begin with this, in many ways to write it. The range is told beside the name anyway.
const USUAL_NAME: [&str; 8] = ["0", "30", "0-30", "-", "mhz", "kiwi", "kiwisdr", "sdr"];
/// Where the list begins. The file is a program for web pages.
const BEGIN: &str = "[";

/// Reads the list. JSON does not allow the comma after the last entry, which is there.
pub fn read(text: &str) -> Option<Vec<Shared>> {
    // The head is made of comments and the name of the list.
    let head = text.find("kiwisdr_com")?;
    let head = text[head..].find("=").map(|at| head + at)?;
    let from = head + text[head..].find(BEGIN)?;
    let list = text[from..=text.rfind(']')?]
        .trim_end_matches(']')
        .trim_end();
    let list = format!("{}]", list.trim_end_matches(','));
    let list: Value = serde_json::from_str(&list).ok()?;
    Some(list.as_array()?.iter().filter_map(radio).collect())
}

/// The name without the words that all have.
fn own_name(name: &str) -> &str {
    let mut rest = name;
    loop {
        let word = rest.split_whitespace().next().unwrap_or_default();
        let plain = word.trim_matches([',', '|', ':']).to_lowercase();
        if word.is_empty() || !(plain.is_empty() || USUAL_NAME.contains(&plain.as_str())) {
            break;
        }
        rest = rest[word.len()..].trim_start();
    }
    if rest.is_empty() { name } else { rest }
}

fn radio(entry: &Value) -> Option<Shared> {
    let given = |key: &str| entry[key].as_str().unwrap_or_default().trim();
    let whole = |key: &str| given(key).parse::<u64>().ok();
    // The places for programs. Old ones do not know that number.
    let programs = whole("ext_api").filter(|n| *n > 0)?;
    let is_off = given("offline") == "yes" || given("status") != "active";
    // Behind a converter, which the driver does not know.
    let is_moved = given("freq_offset")
        .parse::<f64>()
        .is_ok_and(|khz| khz.abs() > 0.1);
    if is_off || is_moved || given("ant_connected") == "0" {
        return None;
    }
    let host = given("url").strip_prefix("http://")?.trim_end_matches('/');
    let (host, port) = match host.rsplit_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().ok().filter(|p| *p > 0)?),
        // Port 80 only leads browsers on to the usual one.
        None => (host, kiwi::DEFAULT_PORT),
    };
    let allowed = |c: char| c.is_ascii_alphanumeric() || ".-".contains(c);
    if host.is_empty() || !host.chars().all(allowed) {
        return None;
    }
    let (low, high) = given("bands").split(',').next()?.split_once('-')?;
    let range: (f64, f64) = (low.parse().ok()?, high.parse().ok()?);
    let place = given("gps").trim_matches(['(', ')']).split_once(',');
    let place = place.and_then(|(latitude, longitude)| {
        let latitude: f64 = latitude.trim().parse().ok()?;
        let longitude: f64 = longitude.trim().parse().ok()?;
        let is_right = latitude.abs() <= 90.0 && longitude.abs() <= 180.0;
        (is_right && (latitude, longitude) != (0.0, 0.0)).then_some(Location {
            latitude,
            longitude,
            height: 0.0,
        })
    });
    let (people, most) = (whole("users")?, whole("users_max")?);
    // The second number is for shortwave alone.
    let quality = given("snr").split(',').next_back();
    let quality = quality
        .and_then(|db| db.parse::<f64>().ok())
        .filter(|db| *db > 0.0);
    let (name, town) = (plain(given("name")), plain(given("loc")));
    Some(Shared {
        address: format!("{}{host}:{port}", kiwi::SCHEME),
        name: match (name.is_empty(), town.is_empty()) {
            (false, _) => own_name(&name).into(),
            (true, false) => town.clone(),
            (true, true) => "KiwiSDR".into(),
        },
        town,
        antenna: plain(given("antenna")),
        kind: "KiwiSDR".into(),
        range,
        center: 7.1e6,
        width: WIDTH,
        can_tune: true,
        place,
        // Nobody knows how many of the others are programs, so there may be fewer.
        taken: people.min(most),
        places: match people < most {
            true => people + programs.min(most - people),
            false => most,
        },
        minutes: 0,
        is_limited: given("sdr_hw").contains("Limits"),
        quality,
        is_open: true,
        converter: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::KIWIS;

    #[test]
    fn reads_the_list() {
        let all = read(KIWIS).unwrap();
        let addresses: Vec<&str> = all.iter().map(|r| r.address.as_str()).collect();
        assert_eq!(
            addresses,
            ["kiwi://192.0.2.10:8073", "kiwi://q3abc.example.com:8073"]
        );
        let first = &all[0];
        assert_eq!(first.name, "Q3ABC");
        assert_eq!(own_name("0 - 30 MHz SDR, Zagreb 0-30"), "Zagreb 0-30");
        assert_eq!(own_name("KiwiSDR"), "KiwiSDR");
        assert_eq!(
            (first.town.as_str(), first.quality),
            ("Berlin, Germany", Some(38.0))
        );
        assert_eq!((first.free(), first.is_limited), (4, true));
        assert_eq!(first.range, (0.0, 30e6));
        assert_eq!(first.place.unwrap().grid(), "JO62qm");
        // One place is left, although two programs may come in.
        assert_eq!((all[1].free(), all[1].is_limited), (1, false));
        assert_eq!((all[1].quality, all[1].place), (None, None));
        assert_eq!(
            read("var kiwisdr_com =\n[\n]\n;").map(|all| all.len()),
            Some(0)
        );
        assert!(read("<html>").is_none());
    }
}
