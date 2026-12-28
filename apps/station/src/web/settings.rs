// SPDX-License-Identifier: MPL-2.0

//! The section `[public]` of the settings.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use perfect_sdr_engine::{MAX_CORRECTION, Mode, SAMPLE_RATES};
use toml::{Table, Value};

use super::domain::Domain;
use super::guard::Limits;
use super::ranges::Ranges;
use crate::config::{only, string};

pub const DEFAULT_PORT: u16 = 7389;
/// More would only be a mistake.
const MOST_LISTENERS: usize = 500;

/// The page for everybody.
#[derive(Clone, Debug, PartialEq)]
pub struct Public {
    pub listen: IpAddr,
    pub port: u16,
    /// Most people at the same time.
    pub listeners: usize,
    pub limits: Limits,
    /// Programs in front of the page on other computers, which say whom they bring.
    pub behind: Vec<IpAddr>,
    pub open: Ranges,
    /// What the page says about the station, each part only if it is not empty.
    pub about: About,
    /// Its name on the internet.
    pub domain: Option<Domain>,
    /// At least one.
    pub bands: Vec<Band>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    pub title: String,
    pub callsign: String,
    pub locator: String,
    pub antenna: String,
    pub radio: String,
    pub computer: String,
    pub text: String,
    pub link: String,
}

/// A radio that visitors can use, and where it stands while no app moves it.
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub name: String,
    /// As in the list of radios. Empty is the first one.
    pub radio: String,
    /// Middle of the band in Hz.
    pub center: f64,
    pub sample_rate: u32,
    /// In dB. `None` leaves it to the radio.
    pub gain_db: Option<f64>,
    pub correction_ppm: f64,
    /// Where a visitor begins, in Hz.
    pub frequency: f64,
    pub mode: Mode,
    pub antenna: String,
}

impl Public {
    pub fn read(table: &Table) -> Result<Self, String> {
        let known = [
            "on",
            "listen",
            "port",
            "listeners",
            "each",
            "minutes",
            "idle",
            "behind",
            "open",
            "title",
            "callsign",
            "locator",
            "antenna",
            "radio",
            "computer",
            "text",
            "link",
            "domain",
            "band",
        ];
        only(table, &known)?;
        let word = |name| string(table, name, "").map(|t| t.trim().to_string());
        let number = |name: &str, usual: i64, least: i64, most: i64| match table.get(name) {
            None => Ok(usual),
            Some(v) => (v.as_integer().filter(|n| (least..=most).contains(n)))
                .ok_or(format!("{name} has to be a number from {least} to {most}")),
        };
        let whole = |name: &str, usual: i64, most: i64| number(name, usual, 1, most);
        let minutes = |count: i64| Duration::from_secs(count as u64 * 60);
        let behind = match table.get("behind") {
            None => Vec::new(),
            Some(all) => {
                let all = all.as_array().into_iter().flatten();
                let all = all.map(|a| a.as_str()?.parse::<IpAddr>().ok());
                all.collect::<Option<_>>()
                    .ok_or("behind has to be a list of addresses such as [\"192.168.1.5\"]")?
            }
        };
        let bands = match table.get("band") {
            Some(Value::Array(all)) if !all.is_empty() => all,
            _ => return Err("[public] needs at least one [[public.band]]".into()),
        };
        let bands = bands.iter().map(|band| match band {
            Value::Table(band) => Band::read(band),
            _ => Err("[[public.band]] has to be a section".into()),
        });
        let link = word("link")?;
        if !link.is_empty() && !link.starts_with("https://") && !link.starts_with("http://") {
            return Err("link has to begin with https://".into());
        }
        Ok(Self {
            listen: string(table, "listen", &Ipv4Addr::UNSPECIFIED.to_string())?
                .parse()
                .map_err(|_| "listen has to be an address such as \"0.0.0.0\"")?,
            port: whole("port", DEFAULT_PORT.into(), 65_535)? as u16,
            listeners: whole("listeners", 10, MOST_LISTENERS as i64)? as usize,
            limits: Limits {
                each: whole("each", 3, MOST_LISTENERS as i64)? as usize,
                daily: Some(number("minutes", 0, 0, 1440)?)
                    .filter(|m| *m > 0)
                    .map(minutes),
                idle: minutes(whole("idle", 60, 1440)?),
            },
            behind,
            open: match table.get("open") {
                None => Ranges::default(),
                Some(Value::Array(words)) => {
                    let words: Option<Vec<&str>> = words.iter().map(Value::as_str).collect();
                    Ranges::read(words.ok_or("open has to be a list of words in quotes")?)?
                }
                Some(_) => return Err("open has to be a list such as [\"amateur\"]".into()),
            },
            about: About {
                title: word("title")?,
                callsign: word("callsign")?,
                locator: word("locator")?,
                antenna: word("antenna")?,
                radio: word("radio")?,
                computer: word("computer")?,
                text: word("text")?,
                link,
            },
            domain: match table.get("domain") {
                None => None,
                Some(Value::Table(domain)) => Some(Domain::read(domain)?),
                Some(_) => return Err("[public.domain] has to be a section".into()),
            },
            bands: bands.collect::<Result<_, _>>()?,
        })
    }

    /// Whether a page can be made with it.
    pub fn check(&self) -> Result<(), String> {
        for band in &self.bands {
            let half = f64::from(band.sample_rate) / 2.0;
            let (low, high) = (band.center - half, band.center + half);
            if self.open.within(low, high).is_empty() {
                return Err(format!(
                    "the band \"{}\" has nothing that is open to visitors, see open",
                    band.name
                ));
            }
            if !self.open.allow(band.frequency, band.mode, None) {
                return Err(format!(
                    "the band \"{}\" begins at {} kHz in {}, which is not open to visitors",
                    band.name,
                    band.frequency / 1e3,
                    band.mode.label()
                ));
            }
        }
        let mut radios: Vec<&str> = self.bands.iter().map(|b| b.radio.as_str()).collect();
        radios.sort_unstable();
        if let Some(twice) = radios.windows(2).find(|r| r[0] == r[1]) {
            let name = twice[0];
            return Err(format!("the radio \"{name}\" has two bands in [public]"));
        }
        Ok(())
    }
}

impl Band {
    fn read(table: &Table) -> Result<Self, String> {
        let known = [
            "name",
            "radio",
            "center",
            "width",
            "gain",
            "correction_ppm",
            "frequency",
            "mode",
            "antenna",
        ];
        only(table, &known)?;
        let number = |name: &str| match table.get(name) {
            None => Ok(None),
            Some(v) => {
                let number = v.as_float().or(v.as_integer().map(|i| i as f64));
                let number = number.filter(|v| v.is_finite());
                number.map(Some).ok_or(format!("{name} has to be a number"))
            }
        };
        let center = number("center")?.ok_or("a band needs center, its middle in kHz")? * 1e3;
        let width = number("width")?.map_or(f64::from(SAMPLE_RATES[0]), |khz| khz * 1e3);
        let sample_rate = SAMPLE_RATES.into_iter().find(|r| f64::from(*r) == width);
        let frequency = number("frequency")?.map_or(center, |khz| khz * 1e3);
        let mode = match table.get("mode") {
            None => super::signals::usual_mode(frequency, 2700.0),
            Some(_) => {
                let name = string(table, "mode", "")?;
                let mut all = Mode::ALL.into_iter();
                all.find(|m| m.label().eq_ignore_ascii_case(&name))
                    .ok_or("mode has to be LSB, USB, CW, AM, NFM or WFM")?
            }
        };
        let name = string(table, "name", "")?;
        Ok(Self {
            name: match name.trim() {
                "" => format!("{} MHz", center / 1e6),
                name => name.into(),
            },
            radio: string(table, "radio", "")?.trim().into(),
            center: Some(center)
                .filter(|c| *c > 0.0)
                .ok_or("center has to be above 0")?,
            sample_rate: sample_rate.ok_or_else(|| {
                let all: Vec<String> = SAMPLE_RATES
                    .iter()
                    .map(|r| (r / 1000).to_string())
                    .collect();
                format!("width has to be {} kHz", all.join(", "))
            })?,
            gain_db: match table.get("gain") {
                Some(Value::String(auto)) if auto == "auto" => None,
                Some(Value::String(_)) => {
                    return Err("gain has to be a number in dB or \"auto\"".into());
                }
                _ => number("gain")?,
            },
            correction_ppm: number("correction_ppm")?
                .unwrap_or(0.0)
                .clamp(-MAX_CORRECTION, MAX_CORRECTION),
            frequency,
            mode,
            antenna: string(table, "antenna", "")?.trim().into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Public, String> {
        let public = Public::read(&text.parse().unwrap())?;
        public.check()?;
        Ok(public)
    }

    #[test]
    fn a_band_needs_little() {
        let public = read("[[band]]\ncenter = 7100").unwrap();
        assert_eq!((public.port, public.listeners), (DEFAULT_PORT, 10));
        let band = &public.bands[0];
        assert_eq!(
            (band.name.as_str(), band.center, band.mode),
            ("7.1 MHz", 7.1e6, Mode::Lsb)
        );
        assert_eq!((band.sample_rate, band.gain_db), (960_000, None));
    }

    #[test]
    fn says_what_is_wrong() {
        for (text, part) in [
            ("", "[[public.band]]"),
            ("[[band]]", "center"),
            ("[[band]]\ncenter = -5", "above 0"),
            ("[[band]]\ncenter = 99700", "nothing that is open"),
            ("[[band]]\ncenter = 7100\nfrequency = 7300", "7300 kHz"),
            ("[[band]]\ncenter = 7100\nwidth = 500", "960, 1920, 2400"),
            ("[[band]]\ncenter = 7100\nmode = \"SSB\"", "LSB"),
            ("[[band]]\ncenter = 7100\ngain = \"much\"", "auto"),
            ("[[band]]\ncentre = 7100", "centre"),
            ("listeners = 0\n[[band]]\ncenter = 7100", "1 to 500"),
            ("open = \"amateur\"\n[[band]]\ncenter = 7100", "list"),
            ("[domain]\n[[band]]\ncenter = 7100", "myradio.duckdns.org"),
            (
                "[domain]\nname = \"a.duckdns.org\"\nservice = \"duckdns\"\n[[band]]\ncenter = 7100",
                "token",
            ),
            (
                "[domain]\nname = \"192.0.2.1\"\n[[band]]\ncenter = 7100",
                "a name",
            ),
            ("link = \"javascript:1\"\n[[band]]\ncenter = 7100", "https"),
            (
                "[[band]]\ncenter = 7100\n[[band]]\ncenter = 14100",
                "two bands",
            ),
        ] {
            let error = read(text).unwrap_err();
            assert!(error.contains(part), "{text}: {error}");
        }
    }
}
