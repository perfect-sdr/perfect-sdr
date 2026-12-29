// SPDX-License-Identifier: MPL-2.0

//! The page of a remote station on which everybody can listen in a browser, for its owner: what the station says about it,
//! what the fields of the app make of that, and what other programs can ask for. How it looks is in `public_view.rs`, its
//! bands are in `public_bands.rs`.

use perfect_sdr_remote::new_password;
use serde_json::{Value, json};

use crate::public_view::PagePart;
use crate::station::*;

/// The heading, and what the info button explains.
pub const PAGE: &str = "Public page";
pub const OPEN: &str = "What visitors may hear";
/// In kHz.
pub const MIDDLE: &str = "Middle of the public band";
pub const START: &str = "Where visitors begin";
pub const BAND_NAME: &str = "Name of the public band";
/// In kHz.
pub const BAND_WIDTH: &str = "Width of the public band";
pub const BAND_TIMES: &str = "Times of the public band";
pub const BAND_GAIN: &str = "Gain of the public band";
pub const BAND_PPM: &str = "Correction of the public band";
pub const BAND_ANTENNA: &str = "Antenna of the public band";
pub const BAND_METER: &str = "Meter of the public band";
pub const TITLE: &str = "Title of the public page";
pub const CALLSIGN: &str = "Callsign on the public page";
pub const LOCATOR: &str = "Locator on the public page";
pub const ANTENNA: &str = "Antenna on the public page";
pub const RADIO: &str = "Radio on the public page";
pub const COMPUTER: &str = "Computer on the public page";
pub const TEXT: &str = "Text on the public page";
pub const LINK: &str = "Link on the public page";
/// A picture at the computer of the station.
pub const LOGO: &str = "Logo of the public page";
pub const PLACES: &str = "Most listeners at once";
pub const EACH: &str = "Most listeners from one address";
pub const MINUTES: &str = "Minutes a day from one address";
pub const IDLE: &str = "Minutes until an idle place goes to others";
/// In seconds.
pub const REWIND: &str = "How far visitors can go back";
/// Such as "7000-7200, 156000-157000", in kHz.
pub const RANGES: &str = "Own ranges for visitors";
pub const NAME: &str = "Name on the internet";
/// Secret. The station has it, and never tells it again.
pub const TOKEN: &str = "Token for the name";
pub const USER: &str = "User for the name";
pub const SERVER: &str = "Server for the name";
pub const OUTSIDE: &str = "Port at the router";
/// Where WebSDR or OpenWebRX is at the station, if it does not find it.
pub const FOLDER: &str = "Folder of WebSDR or OpenWebRX";
/// Which websites of others may show the receiver, and with how many listeners each.
pub const SITES: &str = "Websites with the receiver";
/// A line that all visitors see at once.
pub const NOTICE: &str = "Line for the visitors";
/// The heading of what is announced, and the name of the next one.
pub const EVENTS: &str = "Events and kept places";
pub const EVENT: &str = "Name of the event";
pub const EVENT_TIMES: &str = "Times of the event";
/// In kHz.
pub const EVENT_SPOT: &str = "Frequency of the event";
pub const EVENT_PLACES: &str = "Places kept for the event";
/// Links to other stations that the page shows too.
pub const FRIENDS: &str = "Other stations on the page";
pub const DONATE: &str = "Link for support";
pub const COLOR: &str = "Color of the page";
/// The heading of the switches for what the page offers besides sound.
pub const OFFERS: &str = "What the page offers";
/// The heading of the part that brings their settings.
pub const MOVE_IN: &str = "Move in from WebSDR or OpenWebRX";
pub const ENCRYPTED: &str = "Encrypted page";
pub const HIDDEN: &str = "Hide my address";

/// What the page says about the station: the fields with their names on the screen, what they are called at the station,
/// and an example.
pub const FIELDS: [(&str, &str, &str, &str); 11] = [
    (TITLE, "Title", "title", "Otherwise the name of the station"),
    (CALLSIGN, "Callsign", "callsign", ""),
    (LOCATOR, "Grid locator", "locator", ""),
    (
        ANTENNA,
        "Antenna",
        "antenna",
        "Such as Dipole, 10 m above the ground",
    ),
    (RADIO, "Radio", "radio", "Such as RTL-SDR V3"),
    (COMPUTER, "Computer", "computer", "Such as Raspberry Pi 4"),
    (
        TEXT,
        "About the station",
        "text",
        "Whatever visitors should know",
    ),
    (
        LINK,
        "Link to your website",
        "link",
        "Such as https://club.example",
    ),
    (
        DONATE,
        DONATE,
        "donate",
        "Such as https://club.example/support",
    ),
    (COLOR, COLOR, "color", "Such as #4f9de0"),
    (
        LOGO,
        "Logo, a picture at the station",
        "logo",
        "Such as logo.png, beside its settings",
    ),
];

/// Whole numbers: the field, what it is called at the station, and the least and the most. An empty field is what is usual.
pub const NUMBERS: [(&str, &str, u32, u32, &str); 4] = [
    (PLACES, "listeners", 1, 500, "10"),
    (EACH, "each", 1, 500, "3"),
    (MINUTES, "minutes", 0, 1440, "No limit"),
    (IDLE, "idle", 1, 1440, "60"),
];

/// Every field of this part of the page.
pub const TEXTS: [&str; 39] = [
    MIDDLE,
    START,
    BAND_NAME,
    BAND_WIDTH,
    BAND_TIMES,
    BAND_GAIN,
    BAND_PPM,
    BAND_ANTENNA,
    BAND_METER,
    TITLE,
    CALLSIGN,
    LOCATOR,
    ANTENNA,
    RADIO,
    COMPUTER,
    TEXT,
    LINK,
    LOGO,
    PLACES,
    EACH,
    MINUTES,
    IDLE,
    REWIND,
    RANGES,
    NAME,
    TOKEN,
    USER,
    SERVER,
    OUTSIDE,
    FOLDER,
    SITES,
    NOTICE,
    EVENT,
    EVENT_TIMES,
    EVENT_SPOT,
    EVENT_PLACES,
    FRIENDS,
    DONATE,
    COLOR,
];

/// A band that is added with one press.
pub struct Band {
    pub name: &'static str,
    /// All in kHz.
    pub center: f64,
    pub width: u32,
    pub start: f64,
    pub mode: &'static str,
    /// What has to be open to visitors for it, one of `OPENS`.
    pub needs: &'static str,
}

const fn band(name: &'static str, center: f64, width: u32, start: f64, mode: &'static str) -> Band {
    Band {
        name,
        center,
        width,
        start,
        mode,
        needs: AMATEUR,
    }
}

/// What most owners want, so that they only press a button. The middle is a bit away from where people talk, because many
/// receivers have a mark of their own there.
pub const BANDS: [Band; 14] = [
    band("160 m", 1905.0, 960, 1860.0, "LSB"),
    band("80 m", 3655.0, 960, 3700.0, "LSB"),
    band("40 m", 7105.0, 960, 7090.0, "LSB"),
    band("30 m", 10125.0, 960, 10115.0, "CW"),
    band("20 m", 14185.0, 960, 14200.0, "USB"),
    band("17 m", 18115.0, 960, 18130.0, "USB"),
    band("15 m", 21235.0, 960, 21250.0, "USB"),
    band("12 m", 24935.0, 960, 24950.0, "USB"),
    band("10 m", 28485.0, 960, 28500.0, "USB"),
    band("6 m", 50235.0, 960, 50150.0, "USB"),
    band("2 m", 145005.0, 2400, 145_500.0, "NFM"),
    band("70 cm", 433_405.0, 2400, 433_500.0, "NFM"),
    Band {
        name: "CB",
        center: 27_185.0,
        width: 960,
        start: 27_065.0,
        mode: "AM",
        needs: "cb",
    },
    Band {
        name: "FM radio",
        center: 98_905.0,
        width: 2400,
        start: 99_000.0,
        mode: "WFM",
        needs: "broadcast",
    },
];

/// What a band can be told, as the station calls it. Each is sent, so that nothing of a band that stood there before stays.
pub const BAND_KEYS: [&str; 12] = [
    "name",
    "radio",
    "center",
    "width",
    "frequency",
    "mode",
    "times",
    "gain",
    "correction_ppm",
    "antenna",
    "first",
    "meter",
];

pub const AMATEUR: &str = "amateur";
/// What else can be opened, as the station calls it.
pub const OPENS: [(&str, &str, &str); 3] = [
    (AMATEUR, "Amateur bands", ""),
    (
        "broadcast",
        "Radio stations",
        "FM, medium wave and shortwave",
    ),
    ("cb", "CB", ""),
];

pub const CLOUDFLARE: &str = "cloudflare";
pub const OTHERS: &str = "dyndns2";
/// Who keeps the name at the address of the home: as the station calls it, on the screen, and where one gets a name.
/// Who changes the band of a receiver that has several: the word for the station, how it reads, and what it means.
pub const CHOOSES: [(&str, &str, &str); 3] = [
    (
        "",
        "Only the clock",
        "Each band has its times, and visitors change nothing",
    ),
    (
        "alone",
        "A visitor who is alone",
        "Whoever is the only listener of the receiver chooses its band",
    ),
    (
        "most",
        "Most of the listeners",
        "The band changes when more than half of the listeners ask for it",
    ),
];
pub const CHOOSE: &str = "Who changes the band";

pub const SERVICES: [(&str, &str, &str); 5] = [
    ("none", "No service", ""),
    ("duckdns", "DuckDNS", "https://www.duckdns.org/"),
    ("desec", "deSEC", "https://desec.io/"),
    (CLOUDFLARE, "Cloudflare", "https://dash.cloudflare.com/"),
    (OTHERS, "Others", ""),
];

#[derive(Default)]
pub struct PublicPage {
    /// As it will be after a restart.
    pub on: bool,
    /// The words of `OPENS` that are open.
    pub open: Vec<String>,
    /// One of `SERVICES`.
    pub service: String,
    /// One of `CHOOSES`: who of the visitors changes the band of a receiver that has several.
    pub choose: String,
    pub encrypted: bool,
    pub ipv6: bool,
    pub hidden: bool,
    /// What the station reads for everybody, in the order of `READS`.
    pub reads: [bool; 3],
    /// Whether visitors can go back in time, see what is heard most, and write. In the order of `OFFERED`.
    pub offers: [bool; 3],
    /// `event` and `members` as they stand in the settings.
    pub events: [Vec<Value>; 2],
    /// The bands as the station calls their parts. The fields have those of the chosen one.
    pub bands: Vec<Value>,
    pub band: usize,
    /// While bands are added: which of `BANDS` or, behind them, one of the owner's own, and the radio for each.
    pub adds: Option<Vec<(usize, String)>>,
    /// Which part of the page is shown.
    pub part: PagePart,
    /// On a phone: whether a part is shown, and not their list.
    pub inside: bool,
    /// What the fields said when they were filled, to see what is not saved.
    pub kept: Option<Value>,
}

/// What the station can read for everybody, as it calls it and as the screen does.
pub const READS: [(&str, &str); 3] = [
    ("FT8", "Read FT8 for everybody"),
    ("FT4", "Read FT4 for everybody"),
    ("CW", "Read Morse code for everybody"),
];
/// The names of `PublicPage::offers`, what they are called at the station, and a word about each.
pub const OFFERED: [(&str, &str, &str); 3] = [
    (
        "Going back in time",
        "rewind",
        "Needs memory at the station",
    ),
    (
        "What is heard most",
        "statistics",
        "Visitors see the hours and frequencies of the last 30 days",
    ),
    (
        "Messages to you",
        "messages",
        "At most three an hour from one address",
    ),
];
/// Of `PublicPage::events`.
pub const KINDS: [&str; 2] = ["event", "members"];

/// What of `READS` the settings switch on.
fn told_reads(settings: &Value) -> [bool; 3] {
    let Some(all) = settings["decode"].as_array() else {
        return [true; 3];
    };
    READS.map(|(word, _)| all.iter().any(|a| a == word))
}

/// Which of `OFFERED` the settings switch on.
fn told_offers(settings: &Value) -> [bool; 3] {
    OFFERED.map(|(_, key, _)| match (key, &settings[key]) {
        ("rewind", Value::Number(seconds)) => seconds.as_f64() != Some(0.0),
        ("rewind", _) => true,
        (_, is) => *is == true,
    })
}

/// A number of the station as one types it. Whole numbers have no point.
pub fn number_words(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        _ => value.as_f64().map(|v| v.to_string()).unwrap_or_default(),
    }
}

/// "sunset-sunrise, Sun 09:00-10:30" for the station.
pub fn typed_times(text: &str) -> Vec<String> {
    let times = text.split([',', ';']).map(str::trim);
    times.filter(|t| !t.is_empty()).map(String::from).collect()
}

/// The other way around, also for a single time.
pub fn told_times(told: &Value) -> String {
    let all = told
        .as_array()
        .map_or(std::slice::from_ref(told), Vec::as_slice);
    let all: Vec<&str> = all.iter().filter_map(Value::as_str).collect();
    all.join(", ")
}

/// 1 234 567 bytes are "1.2 MB".
pub fn size(bytes: f64) -> String {
    match bytes {
        b if b >= 1e9 => format!("{:.1} GB", b / 1e9),
        b => format!("{:.1} MB", b / 1e6),
    }
}

pub fn hours(seconds: f64) -> String {
    let minutes = (seconds / 60.0).round() as u64;
    format!("{}:{:02} h", minutes / 60, minutes % 60)
}

/// "club.example 5, school.example" for the station. Without a number a website brings as many as there are places.
fn typed_sites(text: &str) -> Result<Value, String> {
    let mut sites = serde_json::Map::new();
    let parts = text.split([',', ';']).map(str::trim);
    for part in parts.filter(|p| !p.is_empty()) {
        let mut words = part.split_whitespace();
        let site = words.next().unwrap_or_default();
        // People copy whole addresses.
        let site = site.split_once("://").map_or(site, |s| s.1);
        let site = site.split(['/', ':']).next().unwrap_or_default();
        let most = words.next().map_or(Ok(0), str::parse::<u32>);
        match (most, words.next()) {
            (Ok(most), None) if !site.is_empty() => sites.insert(site.into(), json!(most)),
            _ => return Err(format!("“{part}” is no website, such as club.example 5")),
        };
    }
    Ok(match sites.is_empty() {
        true => Value::Null,
        false => Value::Object(sites),
    })
}

/// The other way around.
fn told_sites(told: &Value) -> String {
    let sites = told.as_object().into_iter().flatten();
    let sites = sites.map(|(name, most)| match most.as_u64() {
        Some(most) if most > 0 => format!("{name} {most}"),
        _ => name.clone(),
    });
    sites.collect::<Vec<_>>().join(", ")
}

/// The link that gives one of the kept places, at the frequency of the event.
pub fn event_link(page: &str, code: &str, event: &Value) -> String {
    let khz = event["frequency"].as_f64();
    let mode = event["mode"].as_str();
    let mode = mode.map(|m| format!("&m={m}")).unwrap_or_default();
    let spot = khz.map(|khz| format!("#f={khz}{mode}")).unwrap_or_default();
    format!("{page}?code={code}{spot}")
}

/// The links of other stations. One that was there before keeps the name it has in the settings.
fn typed_friends(text: &str, told: Option<&Value>) -> Value {
    let links = text.split([' ', ',', ';']).filter(|l| !l.is_empty());
    let friends: Vec<Value> = links
        .map(|link| {
            // People copy only the name of the website.
            let link = match link.contains("://") {
                true => link.to_string(),
                false => format!("https://{link}"),
            };
            let mut had = told.and_then(Value::as_array).into_iter().flatten();
            let had = had.find(|f| f["link"].as_str() == Some(&link)).cloned();
            had.unwrap_or(json!({"link": link}))
        })
        .collect();
    match friends.is_empty() {
        true => Value::Null,
        false => json!(friends),
    }
}

/// An address that says little about a person, for other programs.
fn shortened(address: &str) -> String {
    match address.rsplit_once('.') {
        Some((front, _)) => format!("{front}.x"),
        None => address.split(':').take(2).collect::<Vec<_>>().join(":") + "::x",
    }
}

impl Station {
    /// Fills the fields with what the station has said about its page.
    pub fn fill_page(&mut self, told: &Value) {
        let settings = &told["settings"];
        let mut fill = |name: &'static str, text: String| {
            self.texts.insert(name, text);
        };
        for (name, _, key, _) in FIELDS {
            fill(name, settings[key].as_str().unwrap_or_default().into());
        }
        for (name, key, ..) in NUMBERS {
            let number = settings[key].as_u64().filter(|n| *n > 0);
            fill(name, number.map(|n| n.to_string()).unwrap_or_default());
        }
        let rewind = settings["rewind"].as_u64().filter(|s| *s > 0);
        fill(REWIND, rewind.map(|s| s.to_string()).unwrap_or_default());
        let domain = &settings["domain"];
        for (name, key) in [(NAME, "name"), (USER, "user"), (SERVER, "server")] {
            fill(name, domain[key].as_str().unwrap_or_default().into());
        }
        let outside = domain["outside"].as_u64();
        fill(OUTSIDE, outside.map(|p| p.to_string()).unwrap_or_default());
        fill(TOKEN, String::new());
        fill(SITES, told_sites(&settings["sites"]));
        let friends = settings["station"].as_array().into_iter().flatten();
        let friends: Vec<&str> = friends.filter_map(|f| f["link"].as_str()).collect();
        fill(FRIENDS, friends.join(" "));
        // The first time there is something to begin with.
        if !settings["band"].is_array() {
            let own = [(CALLSIGN, "Callsign"), (LOCATOR, "Grid locator")];
            for (name, from) in own {
                let text = self.text(from).trim().to_string();
                self.texts.insert(name, text);
            }
        }
        let words = settings["open"].as_array();
        let words = words.map(|all| all.iter().filter_map(Value::as_str).collect::<Vec<_>>());
        let words = words.unwrap_or_else(|| vec![AMATEUR]);
        // Some owners have a word for another part of the world.
        let is_word = |w: &&str| OPENS.iter().any(|o| o.0 == *w) || w.starts_with(AMATEUR);
        let (open, ranges): (Vec<&str>, Vec<&str>) = words.into_iter().partition(is_word);
        self.texts.insert(RANGES, ranges.join(", "));
        let was = &self.manage.page;
        self.manage.page = PublicPage {
            on: told["on"] == true,
            open: open.into_iter().map(String::from).collect(),
            service: domain["service"].as_str().unwrap_or("none").into(),
            choose: settings["choose"].as_str().unwrap_or_default().into(),
            encrypted: domain["certificate"] == true,
            ipv6: domain["ipv6"] == true,
            hidden: domain["hidden"] == true,
            reads: told_reads(settings),
            offers: told_offers(settings),
            events: KINDS.map(|kind| settings[kind].as_array().cloned().unwrap_or_default()),
            bands: settings["band"].as_array().cloned().unwrap_or_default(),
            band: 0,
            adds: None,
            part: was.part,
            inside: was.inside,
            kept: None,
        };
        self.fill_band();
        let notice = told["notice"].as_str().unwrap_or_default();
        self.texts.insert(NOTICE, notice.into());
        self.manage.page.kept = self.typed_page().ok();
    }

    /// The parts of the page whose fields say something that the station does not know yet, by their names.
    pub fn page_changes(&self) -> Vec<&'static str> {
        let Some(kept) = &self.manage.page.kept else {
            return Vec::new();
        };
        let Ok(now) = self.typed_page() else {
            // What cannot be read is told when it is saved.
            return vec![self.manage.page.part.title()];
        };
        let differs = |keys: &[&str]| keys.iter().any(|key| now[*key] != kept[*key]);
        let mut all = Vec::new();
        if differs(&["on"]) {
            all.push(PAGE);
        }
        for part in PagePart::ALL {
            if differs(part.keys()) {
                all.push(part.title());
            }
        }
        all
    }

    /// Forgets what was typed and not saved.
    pub fn discard_page(&mut self) {
        let page = self.told().map(|t| t.0["station"]["page"].clone());
        if let Some(page) = page.filter(Value::is_object) {
            self.fill_page(&page);
        }
    }

    /// Return was pressed in one of `TEXTS`.
    pub fn page_typed(&mut self, field: &'static str) {
        match field {
            NOTICE => self.show_notice(),
            EVENT | EVENT_TIMES | EVENT_SPOT | EVENT_PLACES => match self.add_event() {
                Ok(()) => self.say("Save and restart, then the visitors see it"),
                Err(why) => self.say(why),
            },
            _ => self.save_page(),
        }
    }

    pub fn show_notice(&mut self) {
        let text = self.text(NOTICE).trim().to_string();
        let said = match text.is_empty() {
            true => "The line is gone",
            false => "All visitors see the line now",
        };
        self.ask_away(said, "notice", json!({"text": text}));
    }

    /// What is typed becomes one of the events. It counts once the page is saved.
    pub fn add_event(&mut self) -> Result<(), String> {
        let word = |name| self.text(name).trim().to_string();
        let (name, times) = (word(EVENT), typed_times(self.text(EVENT_TIMES)));
        if name.is_empty() {
            return Err("The event needs a name".into());
        }
        let mut event = json!({"name": name});
        let spot = word(EVENT_SPOT).replace(',', ".");
        if !spot.is_empty() {
            let khz = spot.parse::<f64>().ok().filter(|k| *k > 0.0);
            event["frequency"] = json!(khz.ok_or(format!("“{spot}” is no frequency"))?);
        }
        let places = word(EVENT_PLACES);
        if !places.is_empty() {
            let places = places.parse::<u32>().ok();
            let places = places.ok_or("The number of places is no whole number")?;
            if places > 0 {
                event["places"] = json!(places);
                event["code"] = json!(new_password());
            }
        }
        let kind = usize::from(times.is_empty());
        if kind == 1 && event["places"].is_null() {
            return Err(
                "Without times it needs places, for members who may come at any time".into(),
            );
        }
        if kind == 0 {
            event["times"] = json!(times);
        }
        self.manage.page.events[kind].push(event);
        for name in [EVENT, EVENT_TIMES, EVENT_SPOT, EVENT_PLACES] {
            self.texts.insert(name, String::new());
        }
        Ok(())
    }

    /// The name on the internet, as the fields say it. `Null` without one.
    fn typed_domain(&self) -> Result<Value, String> {
        let word = |name| self.text(name).trim();
        // People copy whole addresses.
        let name = word(NAME);
        let name = name.split_once("://").map_or(name, |n| n.1);
        let name = name.split(['/', ':']).next().unwrap_or_default();
        if name.is_empty() {
            return Ok(Value::Null);
        }
        let page = &self.manage.page;
        let is_other = page.service == OTHERS;
        let only = |is: bool, text: &str| if is { json!(text) } else { Value::Null };
        let mut domain = json!({
            "name": name,
            "service": page.service,
            "user": only(is_other, word(USER)),
            "server": only(is_other, word(SERVER)),
            "certificate": page.encrypted,
            "ipv6": page.ipv6,
            "hidden": page.hidden && page.service == CLOUDFLARE,
            "outside": null,
        });
        if !word(TOKEN).is_empty() {
            domain["token"] = json!(word(TOKEN));
        }
        if !word(OUTSIDE).is_empty() {
            let port = word(OUTSIDE).parse::<u16>().ok().filter(|p| *p > 0);
            domain["outside"] =
                json!(port.ok_or("The port at the router is a number up to 65535")?);
        }
        Ok(domain)
    }

    /// What the fields say, for the station.
    pub fn typed_page(&self) -> Result<Value, String> {
        let page = &self.manage.page;
        let bands = self.typed_bands()?;
        if bands.is_empty() {
            return match page.on {
                true => Err("Choose a band for your visitors first".into()),
                false => Ok(json!({"on": false})),
            };
        }
        let mut open = page.open.clone();
        for range in self.text(RANGES).split([',', ';']).map(str::trim) {
            if !range.is_empty() {
                let ends = range.split_once('-').map(|(a, b)| (a.trim(), b.trim()));
                let ends =
                    ends.and_then(|(a, b)| Some((a.parse::<f64>().ok()?, b.parse::<f64>().ok()?)));
                let (low, high) = ends
                    .filter(|(low, high)| *low > 0.0 && high > low)
                    .ok_or(format!("“{range}” is no range, such as 7000-7200"))?;
                open.push(format!("{low}-{high}"));
            }
        }
        let mut with = json!({"on": page.on, "open": open, "band": bands});
        for (name, _, key, _) in FIELDS {
            with[key] = json!(self.text(name).trim());
        }
        for (name, key, least, most, _) in NUMBERS {
            let text = self.text(name).trim();
            with[key] = match text.is_empty() {
                true => Value::Null,
                false => {
                    let number = text.parse::<u32>().ok();
                    let number = number.filter(|n| (least..=most).contains(n));
                    json!(number.ok_or(format!("{name} is a whole number from {least} to {most}"))?)
                }
            };
        }
        with["decode"] = match page.reads {
            [true, true, true] => Value::Null,
            reads => (READS.iter().zip(reads))
                .filter(|(_, on)| *on)
                .map(|((word, _), _)| *word)
                .collect(),
        };
        let seconds = self.text(REWIND).trim();
        with["rewind"] = match (page.offers[0], seconds.is_empty()) {
            (false, _) => json!(0),
            (true, true) => Value::Null,
            (true, false) => {
                let seconds = seconds
                    .parse::<u32>()
                    .ok()
                    .filter(|s| (1..=600).contains(s));
                json!(seconds.ok_or("Going back is from 1 to 600 seconds")?)
            }
        };
        with["choose"] = match page.choose.as_str() {
            "" | "clock" => Value::Null,
            rule => json!(rule),
        };
        with["statistics"] = json!(page.offers[1]);
        with["messages"] = json!(page.offers[2]);
        with["domain"] = self.typed_domain()?;
        with["sites"] = typed_sites(self.text(SITES))?;
        let told = self.told().map(|t| &t.0["station"]["page"]["settings"]);
        with["station"] = typed_friends(self.text(FRIENDS), told.map(|t| &t["station"]));
        for (kind, events) in KINDS.iter().zip(&page.events) {
            with[*kind] = match events.is_empty() {
                true => Value::Null,
                false => json!(events),
            };
        }
        Ok(with)
    }

    pub fn save_page(&mut self) {
        self.fit_middle();
        let checked = self.typed_page().and_then(|with| {
            self.check_bands(&with["band"])?;
            Ok(with)
        });
        match checked {
            Ok(with) => {
                // The station starts again and says it anew.
                self.manage.page.kept = Some(with.clone());
                self.ask_away("The station starts again", "page", with)
            }
            Err(why) => self.say(why),
        }
    }

    /// The address for visitors in the same network.
    pub fn page_link(&self, told: &Value) -> Option<String> {
        let port = told["port"].as_u64()?;
        let place = self.away.place.as_ref()?;
        let host = place.split_once("://").map_or(place.as_str(), |p| p.1);
        let host = host.rsplit_once(':').map_or(host, |h| h.0);
        Some(format!("http://{host}:{port}/"))
    }

    pub fn ask_to_move_in(&mut self, what: &'static str) {
        let said = match what {
            "move_in" => {
                "The station starts again. Stop the other program, then switch the public page on"
            }
            _ => "The station has looked. Nothing is changed yet",
        };
        let with = json!({"folder": self.text(FOLDER).trim()});
        self.ask_away(said, what, with);
    }

    /// For other programs.
    pub fn page_command(&mut self, given: &Value) -> Result<Value, String> {
        self.away_command(&json!({"action": "list", "station": given["station"]}))?;
        let action = given["action"].as_str().unwrap_or("list");
        if action != "list" {
            self.forget_last();
        }
        let blocks = "Nobody gets in from there now";
        match action {
            "list" => {}
            "set" => {
                let mut with = given["settings"].clone();
                if !with.is_object() && !with.is_null() {
                    return Err("settings has to be an object".into());
                }
                if !with["domain"]["token"].is_null() {
                    return Err("The person types the token in the app, below Manage".into());
                }
                if let Some(on) = given["on"].as_bool() {
                    with["on"] = json!(on);
                }
                if with.is_null() {
                    return Err("This needs on or settings".into());
                }
                self.ask_away("The station starts again", "page", with);
            }
            "look_to_move_in" | "move_in" => {
                let with = json!({"folder": given["folder"]});
                match action {
                    "move_in" => self.ask_away("The station starts again", "move_in", with),
                    _ => self.ask_away("The station has looked", "look_to_move_in", with),
                }
            }
            "block" => {
                let whom = [&given["id"], &given["address"]];
                let whom = whom.into_iter().find(|w| !w.is_null());
                let whom = whom.ok_or("This needs the id of a listener or an address")?;
                let with = json!({"whom": whom, "hours": given["hours"]});
                self.ask_away(blocks, "block", with);
            }
            "notice" => {
                let text = given["text"].as_str().ok_or("This needs text")?;
                let said = match text.trim().is_empty() {
                    true => "The line is gone",
                    false => "All visitors see the line now",
                };
                self.ask_away(said, "notice", json!({"text": text}));
            }
            "remove_letter" => {
                let id = given["id"]
                    .as_u64()
                    .ok_or("This needs the id of the message")?;
                self.ask_away("The message is deleted", "remove_letter", json!({"id": id}));
            }
            "allow" => {
                let address = given["address"].as_str().ok_or("This needs the address")?;
                let said = "The station lets this address in again";
                self.ask_away(said, "allow", json!({"address": address}));
            }
            _ => {
                return Err(
                    "action is list, set, block, allow, notice, remove_letter, look_to_move_in or move_in"
                        .into(),
                );
            }
        }
        let told = self.away_command(&json!({"action": "list"}))?;
        let mut page = told["now"]["station"]["page"].clone();
        if page["on"] == true {
            page["address"] = json!(self.page_link(&page));
            let far = page["domain"]["link"].as_str().map(String::from);
            let link = far.or(self.page_link(&page));
            page["widgets"] = json!(link.map(|link| format!("{link}widgets")));
        }
        let mut answer = json!({"page": page, "moving": told["now"]["station"]["moving"]});
        for key in ["station", "address", "loading", "problem", "last"] {
            answer[key] = told[key].clone();
        }
        Ok(answer)
    }
}

/// Another middle, if the band around this one does not reach the place where visitors begin. All in kHz.
pub fn middle_for(start: f64, middle: Option<f64>, width: Option<f64>) -> Option<f64> {
    let reaches = |center: f64, width: f64| (start - center).abs() < width / 2.0;
    let known = |center: f64| BANDS.iter().find(|b| b.center == center);
    let width = width.unwrap_or(960.0);
    if let Some(middle) = middle {
        let width = known(middle).map_or(width, |b| f64::from(b.width));
        if reaches(middle, width) {
            return None;
        }
    }
    let near = BANDS.iter().find(|b| reaches(b.center, f64::from(b.width)));
    Some(near.map_or(start - (width / 10.0).min(95.0), |b| b.center))
}

/// Other programs need no address of a listener: they have a number.
pub fn hide_listeners(station: &mut Value) {
    let listeners = station["page"].get_mut("listeners");
    let listeners = listeners.and_then(|l| l.as_array_mut());
    for listener in listeners.into_iter().flatten() {
        let address = listener["address"].as_str().map(shortened);
        listener["address"] = json!(address);
    }
    for kind in ["ipv4", "ipv6"] {
        let own = station.pointer_mut(&format!("/page/domain/{kind}"));
        if let Some(own) = own.filter(|o| o.is_string()) {
            *own = json!(own.as_str().map(shortened));
        }
    }
    let domain = station.pointer_mut("/page/settings/domain");
    if let Some(domain) = domain.and_then(Value::as_object_mut) {
        domain.remove("user");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_band_can_be_used() {
        for band in &BANDS {
            let text = format!(
                "password = \"abcd-efgh-ijkm\"\n[public]\nopen = [\"{}\"]\n[[public.band]]\ncenter = {}\nwidth = {}\nfrequency = {}\nmode = \"{}\"",
                band.needs, band.center, band.width, band.start, band.mode
            );
            let public = perfect_sdr_station::web::Public::read(
                text.parse::<toml::Table>().unwrap()["public"]
                    .as_table()
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(public.check(), Ok(()), "{}", band.name);
        }
    }

    #[test]
    fn the_middle_is_near_the_place_where_visitors_begin() {
        assert_eq!(middle_for(433_500.0, Some(1.0), None), Some(433_405.0));
        assert_eq!(middle_for(7090.0, None, None), Some(7105.0));
        assert_eq!(
            middle_for(97_700.0, Some(7105.0), Some(2400.0)),
            Some(97_605.0)
        );
        assert_eq!(middle_for(97_700.0, Some(97_900.0), Some(2400.0)), None);
        assert_eq!(middle_for(145_500.0, Some(145_005.0), None), None);
    }

    #[test]
    fn addresses_say_little() {
        assert_eq!(shortened("192.0.2.17"), "192.0.2.x");
        assert_eq!(shortened("2001:db8:1:2::"), "2001:db8::x");
        let mut station = json!({"page": {"listeners": [{"id": 3, "address": "192.0.2.17"}]}});
        hide_listeners(&mut station);
        assert!(!station.to_string().contains("17"));
        let mut without = json!({"page": null});
        hide_listeners(&mut without);
    }

    #[test]
    fn websites_are_typed_as_people_copy_them() {
        let typed = typed_sites(" https://club.example/radio 5, school.example ,").unwrap();
        assert_eq!(typed, json!({"club.example": 5, "school.example": 0}));
        assert_eq!(told_sites(&typed), "club.example 5, school.example");
        assert_eq!(typed_sites(&told_sites(&typed)), Ok(typed));
        assert_eq!(typed_sites("  "), Ok(Value::Null));
        for wrong in ["club.example five", "club.example 5 6", "https:///x"] {
            assert!(typed_sites(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn events_have_a_link_of_their_own() {
        assert_eq!(
            typed_times(" Sun 09:00-10:30 ; sunset-sunrise,"),
            ["Sun 09:00-10:30", "sunset-sunrise"]
        );
        assert_eq!(told_times(&json!(["a", "b"])), "a, b");
        assert_eq!(told_times(&json!("18:00-06:00")), "18:00-06:00");
        let page = "http://192.0.2.4:7389/";
        let event = json!({"frequency": 7090.5, "mode": "LSB"});
        assert_eq!(
            event_link(page, "abcd-efgh", &event),
            "http://192.0.2.4:7389/?code=abcd-efgh#f=7090.5&m=LSB"
        );
        let anywhere = event_link(page, "abcd-efgh", &json!({}));
        assert_eq!(anywhere, "http://192.0.2.4:7389/?code=abcd-efgh");
    }

    #[test]
    fn other_stations_keep_their_names() {
        let told = json!([{"name": "Hill", "link": "https://hill.example"}]);
        assert_eq!(
            typed_friends("https://hill.example, valley.example", Some(&told)),
            json!([
                {"name": "Hill", "link": "https://hill.example"},
                {"link": "https://valley.example"}
            ])
        );
        assert_eq!(typed_friends(" ", None), Value::Null);
    }

    #[test]
    fn knows_what_the_page_offers() {
        assert_eq!(told_offers(&json!({})), [true, false, false]);
        assert_eq!(told_reads(&json!({})), [true; 3]);
        let other = json!({"decode": [], "rewind": 0, "statistics": true, "messages": true});
        assert_eq!(told_offers(&other), [false, true, true]);
        assert_eq!(told_reads(&other), [false; 3]);
        let more = json!({"decode": ["CW"], "rewind": 120});
        assert_eq!(told_offers(&more), [true, false, false]);
        assert_eq!(told_reads(&more), [false, false, true]);
    }

    #[test]
    fn numbers_are_short() {
        assert_eq!(size(1_234_567.0), "1.2 MB");
        assert_eq!(size(2.5e9), "2.5 GB");
        assert_eq!(hours(5400.0), "1:30 h");
        assert_eq!(number_words(&json!(7100)), "7100");
        assert_eq!(number_words(&json!(7090.5)), "7090.5");
        assert_eq!(number_words(&json!("auto")), "auto");
        assert_eq!(number_words(&Value::Null), "");
    }
}
