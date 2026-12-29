// SPDX-License-Identifier: MPL-2.0

//! The section `[public]` of the settings.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use perfect_sdr_dsp::ft8::Protocol;
use perfect_sdr_engine::{MAX_CORRECTION, Mode, SAMPLE_RATES};
use perfect_sdr_orbit::Location;
use toml::{Table, Value};

use super::choice::Rule;
use super::domain::Domain;
use super::events::{Event, times};
use super::guard::Limits;
use super::hours::Hours;
use super::ranges::Ranges;
use super::shifts;
use super::stations::Friend;
use crate::config::{only, string, truth};

pub const DEFAULT_PORT: u16 = 7389;
/// More would only be a mistake.
const MOST_LISTENERS: usize = 500;
/// Stands for every website.
pub const ANY: &str = "*";
/// Narrowest band in Hz.
const NARROWEST: f64 = 8_000.0;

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
    /// Whether visitors change the band of a radio that has several, and who of them.
    pub choose: Option<Rule>,
    /// How far visitors may go back in time.
    pub rewind: Duration,
    /// Whether visitors see what was heard most.
    pub statistics: bool,
    /// Whether visitors can write to the owner.
    pub letters: bool,
    /// What the station reads for everybody.
    pub reads: Vec<Protocol>,
    pub reads_morse: bool,
    /// Other websites that may show the receiver and the player, and the most listeners each may bring at the same time. `*` is any.
    pub sites: Vec<(String, Option<usize>)>,
    /// Its name on the internet.
    pub domain: Option<Domain>,
    /// What is announced, and the places that are kept.
    pub events: Vec<Event>,
    /// Other stations that the page shows too.
    pub stations: Vec<Friend>,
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
    /// Where visitors can give something for the station.
    pub donate: String,
    /// Of buttons and links, as `#e6c63c`. Empty is the usual one.
    pub color: String,
    /// A picture beside the settings, or anywhere else on this computer.
    pub logo: String,
}

/// A radio that visitors can use, and where it stands while no app moves it.
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub name: String,
    /// As in the list of radios. Empty is the first one.
    pub radio: String,
    /// Middle of the band in Hz.
    pub center: f64,
    /// What of it visitors see, in Hz.
    pub width: f64,
    /// What the radio is asked for, at least as much.
    pub sample_rate: u32,
    /// What is added to the strength of the signals to have it in dBm. `None` if nobody has measured it.
    pub meter_db: Option<f64>,
    /// In dB. `None` leaves it to the radio.
    pub gain_db: Option<f64>,
    pub correction_ppm: f64,
    /// Where a visitor begins, in Hz.
    pub frequency: f64,
    pub mode: Mode,
    pub antenna: String,
    /// Where visitors begin who have not chosen.
    pub is_first: bool,
    /// When the radio has this band, if it changes between several.
    pub times: Vec<Hours>,
}

/// A color for buttons with black words and for words on the dark page. One that is too dark for that is made lighter.
fn readable(color: &str) -> Option<String> {
    let digits = color
        .strip_prefix('#')
        .filter(|d| d.len() == 6 && d.is_ascii())?;
    let part = |i: usize| u8::from_str_radix(&digits[i * 2..][..2], 16).ok();
    let mut parts = [part(0)?, part(1)?, part(2)?].map(f64::from);
    // As in the rules for readable websites: 4.5 to 1 against the cards of the page.
    let light = |parts: [f64; 3]| {
        let [r, g, b] = parts.map(|p| match p / 255.0 {
            p if p <= 0.04045 => p / 12.92,
            p => ((p + 0.055) / 1.055).powf(2.4),
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let back = light([29.0; 3]) + 0.05;
    while (light(parts) + 0.05) / back < 4.5 {
        parts = parts.map(|p| p + (255.0 - p) * 0.05 + 0.5);
    }
    let [r, g, b] = parts.map(|p| p.min(255.0) as u8);
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

/// The word for Morse code in `decode`.
const MORSE: &str = "CW";

impl Public {
    /// Whether this website may show the receiver: its name, without what makes no difference, and its most listeners.
    pub fn site(&self, name: &str) -> Option<(String, usize)> {
        let name = name.trim_end_matches('.').to_ascii_lowercase();
        let name = name.strip_prefix("www.").unwrap_or(&name);
        let named = |wanted: &str| self.sites.iter().find(|s| s.0 == wanted);
        // The stations of a club play each other on their pages without another word.
        let is_friend = |f: &Friend| f.host().eq_ignore_ascii_case(name);
        if named(name).is_none() && self.stations.iter().any(is_friend) {
            return Some((name.into(), usize::MAX));
        }
        let found = named(name).or_else(|| named(ANY))?;
        Some((name.into(), found.1.unwrap_or(usize::MAX)))
    }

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
            "donate",
            "color",
            "station",
            "logo",
            "decode",
            "rewind",
            "choose",
            "statistics",
            "messages",
            "domain",
            "sites",
            "event",
            "members",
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
        let place = Location::from_grid(&word("locator")?);
        let bands = match table.get("band") {
            Some(Value::Array(all)) if !all.is_empty() => all,
            _ => return Err("[public] needs at least one [[public.band]]".into()),
        };
        let bands = bands.iter().map(|band| match band {
            Value::Table(band) => Band::read(band, place),
            _ => Err("[[public.band]] has to be a section".into()),
        });
        let web = |name| {
            let link = word(name)?;
            let is_fine = ["https://", "http://"].iter().any(|s| link.starts_with(s));
            match link.is_empty() || is_fine {
                true => Ok(link),
                false => Err(format!("{name} has to begin with https://")),
            }
        };
        let (reads, reads_morse) = match table.get("decode") {
            None => (vec![Protocol::Ft8, Protocol::Ft4], true),
            Some(all) => {
                let words = all.as_array().map(|all| all.iter().map(Value::as_str));
                let words: Option<Vec<&str>> = words.and_then(Iterator::collect);
                let words = words.unwrap_or(vec!["?"]);
                let others = words.iter().filter(|w| **w != MORSE);
                let reads: Option<_> = others.map(|w| Protocol::from_name(w)).collect();
                let reads =
                    reads.ok_or("decode has to be a list such as [\"FT8\", \"FT4\", \"CW\"]")?;
                (reads, words.contains(&MORSE))
            }
        };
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
                link: web("link")?,
                donate: web("donate")?,
                color: match word("color")? {
                    color if color.is_empty() => color,
                    color => readable(&color).ok_or("color has to be written as \"#4f9de0\"")?,
                },
                logo: word("logo")?,
            },
            choose: Rule::read(&word("choose")?)?,
            rewind: Duration::from_secs(number("rewind", 30, 0, 600)? as u64),
            statistics: truth(table, "statistics")?,
            letters: truth(table, "messages")?,
            reads,
            reads_morse,
            sites: match table.get("sites") {
                None => Vec::new(),
                Some(Value::Table(sites)) => sites
                    .iter()
                    .map(|(name, most)| site(name, most))
                    .collect::<Result<_, _>>()?,
                Some(_) => return Err("[public.sites] has to be a section".into()),
            },
            domain: match table.get("domain") {
                None => None,
                Some(Value::Table(domain)) => Some(Domain::read(domain)?),
                Some(_) => return Err("[public.domain] has to be a section".into()),
            },
            events: Event::read_all(table, place)?,
            stations: Friend::read_all(table)?,
            bands: bands.collect::<Result<_, _>>()?,
        })
    }

    /// Whether the radio of this band has it now, and when it changes the next time to which one.
    pub fn shift(&self, place: usize, now: f64) -> (bool, Option<(f64, usize)>) {
        let radio = &self.bands[place].radio;
        let same = self.bands.iter().enumerate();
        let same: Vec<_> = same.filter(|(_, b)| b.radio == *radio).collect();
        let times = || same.iter().map(|(_, b)| b.times.as_slice());
        let active = same[shifts::active(times(), now)].0;
        let change = shifts::change(times(), now);
        (
            active == place,
            change.map(|(at, to)| (at.round(), same[to].0)),
        )
    }

    /// What comes next, the first of each event.
    pub fn announced(&self, now: f64) -> Vec<serde_json::Value> {
        let mut all: Vec<_> = self.events.iter().filter_map(|e| e.json(now)).collect();
        let from = |event: &serde_json::Value| event["from"].as_f64().unwrap_or(0.0);
        all.sort_by(|a, b| from(a).total_cmp(&from(b)));
        all
    }

    /// Whether a page can be made with it.
    pub fn check(&self) -> Result<(), String> {
        for band in &self.bands {
            let (low, high) = band.edges();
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
        for band in &self.bands {
            // One radio can change between bands. One of them has no times and counts in all other hours.
            let mut same = self.bands.iter().filter(|b| b.radio == band.radio);
            match same.clone().filter(|b| b.times.is_empty()).count() {
                1 => {}
                0 => {
                    return Err(format!(
                        "one band of the radio \"{}\" has to be without times, for all other hours",
                        band.radio
                    ));
                }
                // Visitors choose between those that have no times.
                _ if self.choose.is_some() => {}
                _ => {
                    let name = same.next().map_or("", |b| &b.radio);
                    return Err(format!(
                        "the radio \"{name}\" has two bands in [public], so one of them needs times"
                    ));
                }
            }
        }
        for event in &self.events {
            let spot = event.spot;
            if spot.is_some_and(|(hz, mode)| !self.open.allow(hz, mode, None)) {
                let name = &event.name;
                return Err(format!(
                    "the frequency of \"{name}\" is not open to visitors"
                ));
            }
        }
        let most = (self.events.iter()).map(|e| e.places).max();
        if most.is_some_and(|m| m > self.listeners) {
            return Err("an event cannot keep more places than there are listeners".into());
        }
        Ok(())
    }
}

impl Band {
    /// Lowest and highest frequency in Hz.
    pub fn edges(&self) -> (f64, f64) {
        let half = self.width / 2.0;
        (self.center - half, self.center + half)
    }

    fn read(table: &Table, place: Option<Location>) -> Result<Self, String> {
        let known = [
            "name",
            "times",
            "radio",
            "center",
            "width",
            "gain",
            "meter",
            "correction_ppm",
            "frequency",
            "mode",
            "antenna",
            "first",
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
        let mut center = number("center")?.ok_or("a band needs center, its middle in kHz")? * 1e3;
        if center <= 0.0 {
            return Err("center has to be above 0".into());
        }
        let width = number("width")?.map_or(f64::from(SAMPLE_RATES[0]), |khz| khz * 1e3);
        let widest = f64::from(SAMPLE_RATES[SAMPLE_RATES.len() - 1]);
        if !(NARROWEST..=widest).contains(&width) {
            let (least, most) = (NARROWEST / 1e3, widest / 1e3);
            return Err(format!("width has to be from {least} to {most} kHz"));
        }
        let mut rates = SAMPLE_RATES.into_iter();
        let frequency = number("frequency")?.map_or(center, |khz| khz * 1e3);
        if (frequency - center).abs() > width / 2.0 {
            // Visitors would begin in silence. The frequency is what the owner wants them to hear. It stays beside the middle,
            // where many receivers have a mark of their own.
            log::warn!(
                "A band of the public page does not reach from its center at {} kHz to its frequency at {} kHz. It is moved there",
                center / 1e3,
                frequency / 1e3
            );
            center = frequency - (width / 10.0).min(95e3);
        }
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
            center,
            width,
            sample_rate: (rates.find(|r| f64::from(*r) >= width))
                .unwrap_or(SAMPLE_RATES[SAMPLE_RATES.len() - 1]),
            meter_db: number("meter")?.map(|db| db.clamp(-200.0, 200.0)),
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
            times: times(table, place)?,
            is_first: truth(table, "first")?,
        })
    }
}

/// Another website, as `"club.example" = 5`.
fn site(name: &str, most: &Value) -> Result<(String, Option<usize>), String> {
    let short = name.trim().to_ascii_lowercase();
    let short = short.strip_prefix("www.").unwrap_or(&short);
    let is_fine = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.');
    if short != ANY && (short.is_empty() || !short.chars().all(is_fine)) {
        return Err(format!(
            "\"{name}\" in [public.sites] has to be a name such as \"club.example\", or \"*\" for every website"
        ));
    }
    let most = most.as_integer().and_then(|n| usize::try_from(n).ok());
    let most =
        most.ok_or("[public.sites] needs the most listeners of each website, 0 is no limit")?;
    Ok((short.into(), Some(most).filter(|n| *n > 0)))
}

/// Where a visitor can begin between these frequencies: at the wanted place if that is open, otherwise in the middle or in the
/// middle of what is open. `None` if nothing is.
pub(crate) fn start_in(
    open: &Ranges,
    low: f64,
    high: f64,
    wanted: Option<(f64, Option<Mode>)>,
) -> Option<(f64, Mode)> {
    let usual = |hz| super::signals::usual_mode(hz, 2700.0);
    let is_inside = |hz: f64| (low..=high).contains(&hz);
    let wanted = wanted.map(|(hz, mode)| (hz, mode.unwrap_or_else(|| usual(hz))));
    let parts = open.within(low, high);
    let middles = parts.iter().map(|part| (part.0 + part.1) / 2.0);
    let middles = std::iter::once((low + high) / 2.0).chain(middles);
    let whole = |hz: f64| (hz / 1e3).round() * 1e3;
    (wanted.into_iter())
        .chain(middles.map(|hz| (whole(hz), usual(whole(hz)))))
        .find(|(hz, mode)| is_inside(*hz) && open.allow(*hz, *mode, None))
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
        assert!(public.reads_morse && public.reads.len() == 2);
        // A slip of the finger.
        let moved = read("[[band]]\ncenter = 1\nwidth = 2400\nfrequency = 433500").unwrap();
        let moved = &moved.bands[0];
        assert_eq!((moved.center, moved.frequency), (433_405e3, 433_500e3));
        assert_eq!(moved.name, "433.405 MHz");
        let some = read("decode = [\"CW\"]\n[[band]]\ncenter = 7100").unwrap();
        assert!(some.reads_morse && some.reads.is_empty());
        let slim = read("[[band]]\ncenter = 7100\nwidth = 192\nmeter = -12.5").unwrap();
        let slim = &slim.bands[0];
        assert_eq!((slim.sample_rate, slim.meter_db), (960_000, Some(-12.5)));
        assert_eq!(slim.edges(), (7_004_000.0, 7_196_000.0));
    }

    #[test]
    fn websites_are_named() {
        let text = "[sites]\n\"www.Club.example\" = 5\n\"*\" = 0\n[[band]]\ncenter = 7100";
        let public = read(text).unwrap();
        let club = Some(("club.example".to_string(), 5));
        for name in ["club.example", "WWW.club.example", "club.example."] {
            assert_eq!(public.site(name), club, "{name}");
        }
        assert_eq!(public.site("other.example").unwrap().1, usize::MAX);
        let public = read("[[band]]\ncenter = 7100").unwrap();
        assert_eq!(public.site("club.example"), None);
    }

    #[test]
    fn says_what_is_wrong() {
        for (text, part) in [
            ("", "[[public.band]]"),
            ("[[band]]", "center"),
            ("[[band]]\ncenter = -5", "above 0"),
            ("[[band]]\ncenter = 99700", "nothing that is open"),
            ("[[band]]\ncenter = 7100\nfrequency = 7300", "7300 kHz"),
            ("[[band]]\ncenter = 7100\nwidth = 5", "from 8 to 2400"),
            ("[[band]]\ncenter = 7100\nmode = \"SSB\"", "LSB"),
            ("[[band]]\ncenter = 7100\ngain = \"much\"", "auto"),
            ("[[band]]\ncentre = 7100", "centre"),
            ("decode = [\"RTTY\"]\n[[band]]\ncenter = 7100", "FT8"),
            ("decode = \"CW\"\n[[band]]\ncenter = 7100", "FT8"),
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
            (
                "[sites]\n\"a b\" = 1\n[[band]]\ncenter = 7100",
                "club.example",
            ),
            (
                "[sites]\n\"a.b\" = \"x\"\n[[band]]\ncenter = 7100",
                "0 is no limit",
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
