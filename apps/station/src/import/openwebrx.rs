// SPDX-License-Identifier: MPL-2.0

//! The settings of OpenWebRX, `settings.json`: about the station, and radios with profiles, one of which is in use at a time.

use std::path::Path;

use perfect_sdr_engine::{SAMPLE_RATES, iq, shift, usb::Stick};
use serde_json::Value;

use super::{Band, Found, plain, read as read_file, websdr::shifted};
use crate::web::labels::{Label, mode};

pub fn read(text: &str, file: &Path, sticks: &[Stick]) -> Result<Found, String> {
    let failed = |e: serde_json::Error| format!("{}: {e}", file.display());
    let all: Value = serde_json::from_str(text).map_err(failed)?;
    let radios = all["sdrs"]
        .as_object()
        .ok_or("These settings name no radios of OpenWebRX")?;
    let mut found = Found {
        program: "OpenWebRX",
        ..Found::default()
    };
    for (from, to) in [
        ("receiver_name", "title"),
        ("receiver_location", "place"),
        ("photo_title", "antenna"),
        ("photo_desc", "text"),
    ] {
        let words = plain(all[from].as_str().unwrap_or_default());
        if !words.is_empty() {
            found.about.insert(to.into(), words.into());
        }
    }
    // The place belongs to the text, there is no field of its own.
    if let Some(place) = found.about.remove("place") {
        let place = place.as_str().unwrap_or_default().to_string();
        let text = found.about.get("text").and_then(Value::as_str);
        let text = text.map_or(place.clone(), |text| format!("{place}. {text}"));
        found.about.insert("text".into(), text.into());
    }
    let at = |key: &str| all["receiver_gps"][key].as_f64();
    if let (Some(lat), Some(lon)) = (at("lat"), at("lon")) {
        // As exact as amateurs usually say it.
        if let Some(locator) = locator(lat, lon) {
            found.about.insert("locator".into(), locator.into());
        }
    }
    if let Some(most) = all["max_clients"].as_u64() {
        found
            .about
            .insert("listeners".into(), most.clamp(1, 500).into());
    }
    if all["receiver_admin"]
        .as_str()
        .is_some_and(|a| !a.is_empty())
    {
        found.note(
            "Your e-mail address is not taken over, because visitors would see it",
            "",
        );
    }
    let mut picks = 0;
    for (id, radio) in radios {
        let name = radio["name"].as_str().unwrap_or(id).trim().to_string();
        if radio["enabled"] == false {
            continue;
        }
        let Some(profiles) = radio["profiles"].as_object().filter(|p| !p.is_empty()) else {
            found.note(
                "The band {} is left out, because its settings are not complete",
                name,
            );
            continue;
        };
        let mut all = profiles.values();
        let Some(profile) = all.next() else {
            continue;
        };
        let others: Vec<&str> = all.filter_map(|p| p["name"].as_str()).collect();
        if !others.is_empty() {
            found.note(
                "A radio has one band for visitors here, so these profiles are left out: {}",
                others.join(", "),
            );
        }
        let number = |key: &str| {
            let own = [&profile[key], &radio[key]];
            own.into_iter()
                .find_map(|v| v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()))
        };
        let (Some(center), Some(width)) = (number("center_freq"), number("samp_rate")) else {
            found.note(
                "The band {} is left out, because its settings are not complete",
                name,
            );
            continue;
        };
        let widest = f64::from(SAMPLE_RATES[SAMPLE_RATES.len() - 1]);
        let mut band = Band {
            name: plain(profile["name"].as_str().unwrap_or(&name)),
            center,
            width: width.min(widest),
            gain_db: number("rf_gain"),
            correction_ppm: number("ppm").unwrap_or_default(),
            start: number("start_freq").map(|hz| {
                let word = profile["start_mod"]
                    .as_str()
                    .or(radio["start_mod"].as_str());
                (hz, word.and_then(mode))
            }),
            ..Band::default()
        };
        if width > widest {
            found.note(
                "The band {} becomes a bit narrower, 2400 kHz at most",
                band.name.clone(),
            );
        }
        let Some((address, is_guess)) = address(radio, &band, width, sticks, &mut picks) else {
            let kind = radio["type"].as_str().unwrap_or("?");
            found.note(
                "The radio {} is left out, because its kind is not known here",
                format!("{name} ({kind})"),
            );
            continue;
        };
        if is_guess {
            found.note("Look whether the radio of {} is the right one. OpenWebRX does not say its serial number", band.name.clone());
        }
        band.radio = address;
        if let Some(offset) = number("lfo_offset").filter(|o| *o != 0.0) {
            band.radio = shift::address(shifted(center + offset, center, &mut band), &band.radio);
        }
        found.bands.push(band);
    }
    let folder = file.parent().unwrap_or(Path::new("."));
    if let Ok(text) = read_file(&folder.join("bookmarks.json")) {
        let all: Value = serde_json::from_str(&text).unwrap_or_default();
        let all = all.as_array().into_iter().flatten();
        let lines = all.filter_map(|b| {
            let word = b["modulation"].as_str().and_then(mode);
            let word = word.map_or(String::new(), |m| m.label().to_lowercase());
            let khz = b["frequency"].as_f64()? / 1e3;
            Some(format!("{khz}{word} {}", b["name"].as_str()?))
        });
        found.labels = Label::read_all(&lines.collect::<Vec<_>>().join("\n"));
    }
    let picture = folder.join("receiver_avatar");
    let endings = ["png", "jpg", "webp"].map(|e| picture.with_extension(e));
    found.logo = endings.into_iter().find(|f| f.is_file());
    found.note(
        "Decoders in the browser, the map and the users of OpenWebRX are not taken over",
        "",
    );
    Ok(found)
}

/// The address of a radio, and whether another one could be meant. `picks` counts the RTL-SDR sticks without a serial number.
fn address(
    radio: &Value,
    band: &Band,
    width: f64,
    sticks: &[Stick],
    picks: &mut usize,
) -> Option<(String, bool)> {
    let word = |key: &str| match &radio[key] {
        Value::String(text) => text.trim().to_string(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    };
    let device = word("device");
    let remote = Some(word("remote")).filter(|r| !r.is_empty() && !r.contains(char::is_whitespace));
    let sure = |address: String| Some((address, false));
    let of_kind = |kind: &str| {
        // Soapy writes serial numbers like this.
        let serial = device
            .split(',')
            .find_map(|p| p.trim().strip_prefix("serial="));
        let serial = serial.unwrap_or(&device);
        let is_fine = !serial.is_empty() && !serial.contains([' ', '=', ',']);
        let address = match is_fine {
            true => format!("usb:{kind}/{serial}"),
            false => format!("usb:{kind}"),
        };
        let twins = sticks
            .iter()
            .filter(|s| s.address.starts_with(&format!("usb:{kind}")));
        Some((address, !is_fine && twins.count() > 1))
    };
    match radio["type"].as_str()? {
        "rtl_sdr" | "rtl_sdr_soapy" => {
            let is_rtl = |s: &&Stick| !s.address.contains('/');
            let all: Vec<&Stick> = sticks.iter().filter(is_rtl).collect();
            // It is a serial number or a place in the list, like in the tools of the driver.
            let known = all.iter().find(|s| {
                let serial = s.address.strip_prefix("usb:").unwrap_or_default();
                !device.is_empty() && serial.split('@').next() == Some(&device)
            });
            if let Some(known) = known {
                return sure(known.address.clone());
            }
            let place = device.parse::<usize>().ok().filter(|_| device.len() < 3);
            if place.is_none() && !device.is_empty() {
                return sure(format!("usb:{device}"));
            }
            let place = place.unwrap_or(*picks);
            *picks += 1;
            let address = all.get(place).map_or("usb".into(), |s| s.address.clone());
            Some((address, all.len() != 1))
        }
        "rtl_tcp" => sure(match remote? {
            place if place.contains(':') => place,
            host => format!("{host}:1234"),
        }),
        "airspy" => of_kind("airspy"),
        "airspyhf" => of_kind("airspyhf"),
        "hackrf" => of_kind("hackrf"),
        "sdrplay" => of_kind("sdrplay"),
        "hpsdr" => sure(format!("hl2://{}", remote?)),
        "pluto_sdr" | "plutosdr" => {
            let place = remote.unwrap_or_default();
            sure(format!("pluto://{}", place.trim_start_matches("ip:")))
        }
        "fifi_sdr" if !device.is_empty() => {
            let plan = iq::Plan {
                device,
                center: band.center,
                rate: width as u32,
                swap: false,
                mono: false,
            };
            sure(plan.address())
        }
        _ => None,
    }
}

/// Six signs of the grid locator.
fn locator(lat: f64, lon: f64) -> Option<String> {
    if !(-90.0..90.0).contains(&lat) || !(-180.0..180.0).contains(&lon) || (lat, lon) == (0.0, 0.0)
    {
        return None;
    }
    let (x, y) = ((lon + 180.0) / 2.0, lat + 90.0);
    let sign = |first: u8, value: f64| char::from(first + value as u8);
    Some(String::from_iter([
        sign(b'A', x / 10.0),
        sign(b'A', y / 10.0),
        sign(b'0', x % 10.0),
        sign(b'0', y % 10.0),
        sign(b'a', x.fract() * 24.0),
        sign(b'a', y.fract() * 24.0),
    ]))
}

#[cfg(test)]
mod tests {
    use perfect_sdr_engine::Mode;

    use super::*;

    #[test]
    fn takes_radios_and_profiles() {
        let text = r#"{"version": 8, "max_clients": 20, "receiver_name": "Hill", "receiver_location": "Somewhere",
            "receiver_gps": {"lat": 52.52, "lon": 13.405}, "receiver_admin": "a@example.com",
            "photo_desc": "A <i>loop</i>", "sdrs": {
            "a": {"name": "Stick", "type": "rtl_sdr", "device": "0077", "ppm": 3, "lfo_offset": 125000000, "profiles": {
                "x": {"name": "20 m", "center_freq": 14150000, "samp_rate": 2048000, "start_freq": 14074000, "start_mod": "usb", "rf_gain": 29},
                "y": {"name": "40 m", "center_freq": 7100000, "samp_rate": 2048000}}},
            "b": {"name": "Net", "type": "rtl_tcp", "remote": "radio.local:1234", "rf_gain": "auto", "profiles": {
                "z": {"name": "2 m", "center_freq": 145000000, "samp_rate": 2400000, "start_freq": 145500000, "start_mod": "nfm"}}},
            "c": {"name": "HF+", "type": "airspyhf", "profiles": {"z": {"name": "80 m", "center_freq": 3700000, "samp_rate": 768000}}},
            "d": {"name": "Big", "type": "sddc", "profiles": {"z": {"center_freq": 1, "samp_rate": 2}}},
            "e": {"name": "Off", "type": "rtl_sdr", "enabled": false, "profiles": {"z": {"center_freq": 1, "samp_rate": 2}}}}}"#;
        let sticks = ["usb:0001", "usb:0077@1-2"].map(|address| Stick {
            name: String::new(),
            address: address.into(),
        });
        let found = read(text, Path::new("/nowhere/settings.json"), &sticks).unwrap();
        let told: Vec<_> = found
            .bands
            .iter()
            .map(|b| (b.name.as_str(), b.radio.as_str(), b.gain_db))
            .collect();
        let up = shift::address(139_150_000.0 / (1.0 + 3e-6) - 14_150_000.0, "usb:0077@1-2");
        assert_eq!(
            told,
            [
                ("20 m", up.as_str(), Some(29.0)),
                ("2 m", "radio.local:1234", None),
                ("80 m", "usb:airspyhf", None),
            ]
        );
        assert_eq!(found.bands[1].start, Some((145.5e6, Some(Mode::Nfm))));
        assert_eq!(found.about["locator"], "JO62qm");
        assert_eq!(found.about["text"], "Somewhere. A loop");
        let notes: Vec<&str> = found.notes.iter().map(|n| n.with.as_str()).collect();
        assert!(
            notes.contains(&"40 m") && notes.contains(&"Big (sddc)"),
            "{notes:?}"
        );
    }
}
