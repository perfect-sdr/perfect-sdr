// SPDX-License-Identifier: MPL-2.0

//! The section `[public]` of the settings.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use perfect_sdr_dsp::ft8::Protocol;
use perfect_sdr_engine::{MAX_CORRECTION, Mode, SAMPLE_RATES};
use toml::{Table, Value};

use super::domain::Domain;
use super::guard::Limits;
use super::ranges::Ranges;
use crate::config::{only, string};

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
    /// How far visitors may go back in time.
    pub rewind: Duration,
    /// What the station reads for everybody.
    pub reads: Vec<Protocol>,
    pub reads_morse: bool,
    /// Other websites that may show the receiver and the player, and the most listeners each may bring at the same time. `*` is any.
    pub sites: Vec<(String, Option<usize>)>,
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
}

/// The word for Morse code in `decode`.
const MORSE: &str = "CW";

impl Public {
    /// Whether this website may show the receiver: its name, without what makes no difference, and its most listeners.
    pub fn site(&self, name: &str) -> Option<(String, usize)> {
        let name = name.trim_end_matches('.').to_ascii_lowercase();
        let name = name.strip_prefix("www.").unwrap_or(&name);
        let named = |wanted: &str| self.sites.iter().find(|s| s.0 == wanted);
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
            "logo",
            "decode",
            "rewind",
            "domain",
            "sites",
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
                link,
                logo: word("logo")?,
            },
            rewind: Duration::from_secs(number("rewind", 30, 0, 600)? as u64),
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
            bands: bands.collect::<Result<_, _>>()?,
        })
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
    /// Lowest and highest frequency in Hz.
    pub fn edges(&self) -> (f64, f64) {
        let half = self.width / 2.0;
        (self.center - half, self.center + half)
    }

    fn read(table: &Table) -> Result<Self, String> {
        let known = [
            "name",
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
        let center = number("center")?.ok_or("a band needs center, its middle in kHz")? * 1e3;
        let width = number("width")?.map_or(f64::from(SAMPLE_RATES[0]), |khz| khz * 1e3);
        let widest = f64::from(SAMPLE_RATES[SAMPLE_RATES.len() - 1]);
        if !(NARROWEST..=widest).contains(&width) {
            let (least, most) = (NARROWEST / 1e3, widest / 1e3);
            return Err(format!("width has to be from {least} to {most} kHz"));
        }
        let mut rates = SAMPLE_RATES.into_iter();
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
            is_first: match table.get("first") {
                None => false,
                Some(first) => first.as_bool().ok_or("first has to be true or false")?,
            },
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
