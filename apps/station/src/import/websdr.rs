// SPDX-License-Identifier: MPL-2.0

//! The settings of WebSDR, `websdr.cfg`: each line is a word and what belongs to it, first for all, then for each `band`.
//! Written after the explanations that its author gives with the program.

use std::path::Path;

use perfect_sdr_engine::{SAMPLE_RATES, iq, shift};

use super::{Band, Found, plain, read as read_file};
use crate::web::labels::{Label, mode};

/// The part of a sound card's band that is worth showing.
const GOOD_PART: f64 = 0.92;
/// Highest frequency of a stick in Hz, and what one is told that does not listen to it.
const HIGHEST: f64 = 1_766e6;
const STANDS_AT: f64 = 1_000e6;
/// Ports below need the administrator.
const FREE_PORTS: u16 = 1024;
/// Longest name for the page.
const LONGEST_TITLE: usize = 50;

/// What stands below `band`.
#[derive(Default)]
struct Raw {
    band: Band,
    device: String,
    rate: f64,
    /// Middle in Hz, if it is known, and where the radio stands.
    center: Option<f64>,
    tuned: Option<f64>,
    is_mono: bool,
    swaps: bool,
}

pub fn read(text: &str, file: &Path) -> Result<Found, String> {
    let mut found = Found {
        program: "WebSDR",
        ..Found::default()
    };
    let mut raws: Vec<Raw> = Vec::new();
    let mut antenna = String::new();
    let mut initial = None;
    let mut logo = None;
    let mut pages = vec!["pub2".to_string(), "pub".to_string()];
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        let number = || rest.split_whitespace().next()?.parse::<f64>().ok();
        let count = |least: f64, most: f64| number().map(|n| n.clamp(least, most) as u64);
        match (word, raws.last_mut()) {
            ("band", _) => {
                let mut raw = Raw::default();
                raw.band.name = plain(rest);
                raw.band.antenna = antenna.clone();
                raws.push(raw);
            }
            ("initial", _) => {
                let mut words = rest.split_whitespace();
                let khz = words.next().and_then(|k| k.parse::<f64>().ok());
                initial = khz.map(|khz| (khz * 1e3, words.next().and_then(mode)));
            }
            ("device", Some(raw)) => raw.device = rest.into(),
            ("samplerate", Some(raw)) => raw.rate = number().unwrap_or_default(),
            ("centerfreq", Some(raw)) => raw.center = number().map(|khz| khz * 1e3),
            ("progfreq", Some(raw)) => raw.tuned = number().map(|khz| khz * 1e3),
            ("noniq", Some(raw)) => raw.is_mono = true,
            ("swapiq", Some(raw)) => raw.swaps = true,
            ("antenna", Some(raw)) => raw.band.antenna = plain(rest),
            ("antenna", None) => antenna = plain(rest),
            ("delay", _) => found.note("Holding the sound back for contests is not possible here", ""),
            ("gain", Some(_)) => found.note("The strength of signals is shown in dB of the receiver. If you know the strength of one signal in dBm, write the difference as meter", ""),
            ("equalize" | "hpf" | "balance", Some(_)) => found.note("The setting {} is not taken over", word),
            ("maxusers", _) => {
                if let Some(n) = count(1.0, 500.0) {
                    found.about.insert("listeners".into(), n.into());
                }
            }
            ("idletimeout", _) => {
                if let Some(seconds) = number().filter(|s| *s > 0.0) {
                    let minutes = (seconds / 60.0).ceil().clamp(1.0, 1440.0) as u64;
                    found.about.insert("idle".into(), minutes.into());
                }
            }
            ("tcpport", _) => match rest.parse::<u16>() {
                Ok(port) if port >= FREE_PORTS => {
                    found.about.insert("port".into(), port.into());
                }
                _ => found.note("The page gets a port of its own, because the old one, {}, belongs to the administrator. Lead that port of the router to the new one", rest),
            },
            ("hostname", _) => {
                let name = rest.to_ascii_lowercase();
                let is_name = name.contains('.') && name.parse::<std::net::IpAddr>().is_err();
                if is_name {
                    let domain = serde_json::json!({"name": name, "service": "none"});
                    found.about.insert("domain".into(), domain);
                }
            }
            ("public" | "public2", _) => pages.push(rest.into()),
            ("org", _) => {
                let (word, rest) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                let rest = plain(rest);
                match word {
                    "qth" => {
                        found.about.insert("locator".into(), rest.into());
                    }
                    "description" if !rest.is_empty() => {
                        found.about.insert("title".into(), title(&rest).into());
                        found.about.insert("text".into(), rest.into());
                    }
                    "logo" if !rest.is_empty() => logo = Some(rest),
                    "email" => found.note("Your e-mail address is not taken over, because visitors would see it", ""),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    let folder = file.parent().unwrap_or(Path::new("."));
    // The settings are in the folder of the program, or in one below.
    let folders = [Some(folder), folder.parent()];
    let near = |names: &[String]| {
        let all = folders.iter().flatten();
        let mut all = all.flat_map(|f| names.iter().map(move |n| f.join(n)));
        all.find(|f| f.is_file())
    };
    if let Some(name) = logo {
        let places: Vec<String> = pages.iter().map(|p| format!("{p}/{name}")).collect();
        found.logo = near(&places).or_else(|| near(&[name]));
    }
    let names = ["cfg/stationinfo.txt", "stationinfo.txt"].map(String::from);
    if let Some(names) = near(&names) {
        found.labels = Label::read_all(&read_file(&names)?);
    }
    for raw in raws {
        raw.finish(&mut found);
    }
    if let Some(start) = initial {
        let is_in = |b: &&mut Band| (b.edges().0..=b.edges().1).contains(&start.0);
        if let Some(band) = found.bands.iter_mut().find(is_in) {
            (band.start, band.is_first) = (Some(start), true);
        }
    }
    found.note(
        "A design of your own stays with WebSDR, and so do its pages, chat and logbook",
        "",
    );
    found.note(
        "WebSDR.org lists only stations that run WebSDR, so yours leaves its list",
        "",
    );
    Ok(found)
}

/// The beginning of the description, as a name.
fn title(text: &str) -> String {
    let end = text.find([',', ';', '(', '.']).unwrap_or(text.len());
    text[..end].trim().chars().take(LONGEST_TITLE).collect()
}

impl Raw {
    fn finish(self, found: &mut Found) {
        let mut band = self.band;
        let name = band.name.clone();
        let center = self.center.filter(|_| !self.device.is_empty());
        // A band that begins at zero has a middle too.
        let center = center.filter(|c| self.rate > 0.0 && (*c > 0.0 || self.is_mono));
        let Some(center) = center else {
            found.note(
                "The band {} is left out, because its settings are not complete",
                name,
            );
            return;
        };
        (band.center, band.width) = (center, self.rate);
        if let Some(radio) = self.device.strip_prefix("!rtlsdr") {
            let mut words = radio.split_whitespace();
            let Some(address) = words.next().filter(|a| a.contains(':')) else {
                found.note(
                    "The band {} is left out, because its settings are not complete",
                    name,
                );
                return;
            };
            let ppm = words.next().and_then(|p| p.parse::<f64>().ok());
            band.correction_ppm = ppm.unwrap_or_default();
            band.radio = address.into();
            if let Some(tuned) = self.tuned.filter(|t| *t != center) {
                band.radio = shift::address(shifted(tuned, center, &mut band), address);
            }
            // No stick gets there, and WebSDR cannot say it to one either. So the program in front of it does that already.
            if self.tuned.is_none() && center > HIGHEST {
                band.radio = shift::address(shifted(STANDS_AT, center, &mut band), address);
                found.note("No receiver of this kind reaches the band {} by itself. As in WebSDR, the program at its address has to be on the right frequency already", name.clone());
            }
            let widest = f64::from(SAMPLE_RATES[SAMPLE_RATES.len() - 1]);
            if band.width > widest {
                band.width = widest;
                found.note("The band {} becomes a bit narrower, 2400 kHz at most", name);
            }
        } else {
            let mut device = self.device.as_str();
            if let Some(card) = device.strip_prefix('$') {
                device = card.trim();
            } else if !device.starts_with('/') || device.starts_with("/dev/dsp") {
                found.note("The band {} is left out, because OSS sound cards are not supported. Use the ALSA name of the card, such as $hw:1,0", name);
                return;
            }
            // Mono begins at its lower edge.
            let width = self.rate * if self.is_mono { 0.5 } else { 1.0 };
            if self.is_mono {
                band.center += width / 2.0;
            }
            band.width = width * GOOD_PART;
            let plan = iq::Plan {
                device: device.into(),
                center,
                rate: self.rate as u32,
                swap: self.swaps,
                mono: self.is_mono,
            };
            band.radio = plan.address();
            if !matches!(iq::Plan::read(&band.radio), Some(Ok(_)))
                || band.radio.contains(char::is_whitespace)
            {
                found.note(
                    "The band {} is left out, because its settings are not complete",
                    name,
                );
                return;
            }
        }
        found.bands.push(band);
    }
}

/// How much higher the radio is tuned. The error of its crystal counts where it stands, not where the signal is.
pub fn shifted(tuned: f64, center: f64, band: &mut Band) -> f64 {
    let ppm = std::mem::take(&mut band.correction_ppm);
    tuned / (1.0 + ppm / 1e6) - center
}

#[cfg(test)]
mod tests {
    use perfect_sdr_engine::Mode;

    use super::*;

    fn found(text: &str) -> Found {
        read(text, Path::new("/nowhere/websdr.cfg")).unwrap()
    }

    #[test]
    fn takes_every_kind_of_radio() {
        let found = found(
            "maxusers 60\ntcpport 80\nhostname Radio.Example.com\nidletimeout 90\norg qth IO91\norg email a@example.com\n\
             org description Hill WebSDR, with a <b>loop</b>.\nantenna Loop\ninitial 10489690 usb\n\
             band stick\ndevice !rtlsdr 127.0.0.1:5908 1\nsamplerate 2048000\ncenterfreq 50990\n\
             band dish\ndevice !rtlsdr 127.0.0.1:5909 -10\nsamplerate 512000\ncenterfreq 10489675\nprogfreq 739675\nantenna Dish\n\
             band pipe\ndevice /tmp/fifo-1\nsamplerate 192000\ncenterfreq 3650\nswapiq\n\
             band long\ndevice $hw:1,0\nsamplerate 96000\ncenterfreq 0\nnoniq\n\
             band old\ndevice 1 /dev/dsp0\nsamplerate 96000\ncenterfreq 7050\n\
             band wide\ndevice !rtlsdr h:1\nsamplerate 2880000\ncenterfreq 145000\ndelay 5\n",
        );
        let told: Vec<_> = found
            .bands
            .iter()
            .map(|b| (b.name.as_str(), b.radio.as_str(), b.center, b.width))
            .collect();
        let shift = 739_675_000.0 / (1.0 - 10e-6) - 10_489_675_000.0;
        let dish = shift::address(shift, "127.0.0.1:5909");
        assert_eq!(
            told,
            [
                ("stick", "127.0.0.1:5908", 50_990e3, 2048e3),
                ("dish", dish.as_str(), 10_489_675e3, 512e3),
                (
                    "pipe",
                    "iq:/tmp/fifo-1?center=3650&rate=192000&swap",
                    3650e3,
                    192e3 * 0.92
                ),
                (
                    "long",
                    "iq:hw:1,0?center=0&rate=96000&mono",
                    24e3,
                    48e3 * 0.92
                ),
                ("wide", "h:1", 145_000e3, 2400e3),
            ]
        );
        assert_eq!(
            (found.bands[0].correction_ppm, found.bands[1].correction_ppm),
            (1.0, 0.0)
        );
        assert_eq!(found.bands[1].start, Some((10_489_690e3, Some(Mode::Usb))));
        assert!(found.bands[1].is_first && !found.bands[0].is_first);
        assert_eq!(
            (
                found.bands[0].antenna.as_str(),
                found.bands[1].antenna.as_str()
            ),
            ("Loop", "Dish")
        );
        assert_eq!(found.about["title"], "Hill WebSDR");
        assert_eq!(found.about["text"], "Hill WebSDR, with a loop .");
        assert_eq!(
            (&found.about["listeners"], &found.about["idle"]),
            (&60.into(), &2.into())
        );
        assert_eq!(found.about["domain"]["name"], "radio.example.com");
        assert!(!found.about.contains_key("port"));
        let notes: Vec<&str> = found.notes.iter().map(|n| n.with.as_str()).collect();
        for with in ["80", "old", "wide"] {
            assert!(notes.contains(&with), "{notes:?}");
        }
        assert!(!format!("{:?}", found.about).contains("a@example.com"));
    }
}
