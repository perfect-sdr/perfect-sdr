// SPDX-License-Identifier: MPL-2.0

//! The page of a remote station on which everybody can listen in a browser, for its owner: how it is set, who listens now, who is
//! blocked, and how much it is used. It stands below Manage, see `manage.rs`.

use gpui::{Context, Div, SharedString, div, px};
use serde_json::{Value, json};

use crate::phone::kit::two_lines;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

/// The heading, and what the info button explains.
pub const PAGE: &str = "Public page";
pub const OPEN: &str = "What visitors may hear";
/// In kHz.
pub const MIDDLE: &str = "Middle of the public band";
pub const START: &str = "Where visitors begin";
pub const CALLSIGN: &str = "Callsign on the public page";
pub const LOCATOR: &str = "Locator on the public page";
pub const ANTENNA: &str = "Antenna on the public page";
pub const RADIO: &str = "Radio on the public page";
pub const COMPUTER: &str = "Computer on the public page";
pub const TEXT: &str = "Text on the public page";
pub const PLACES: &str = "Most listeners at once";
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
/// The heading of the part that brings their settings.
pub const MOVE_IN: &str = "Move in from WebSDR or OpenWebRX";
const ENCRYPTED: &str = "Encrypted page";
const HIDDEN: &str = "Hide my address";

/// The fields with their names on the screen, what they are called at the station, and an example.
const FIELDS: [(&str, &str, &str, &str); 7] = [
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
    (PLACES, "Most listeners at once", "listeners", "10"),
];

/// Every field of this part of the page.
pub const TEXTS: [&str; 16] = [
    MIDDLE, START, CALLSIGN, LOCATOR, ANTENNA, RADIO, COMPUTER, TEXT, PLACES, NAME, TOKEN, USER,
    SERVER, OUTSIDE, FOLDER, SITES,
];

struct Band {
    name: &'static str,
    /// All in kHz.
    center: f64,
    width: u32,
    start: f64,
    mode: &'static str,
}

const fn band(name: &'static str, center: f64, width: u32, start: f64, mode: &'static str) -> Band {
    Band {
        name,
        center,
        width,
        start,
        mode,
    }
}

/// Amateur bands, so that most owners only press one button. The middle is a bit away from where people talk, because many
/// receivers have a mark of their own there.
const BANDS: [Band; 12] = [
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
];

const AMATEUR: &str = "amateur";
/// What else can be opened, as the station calls it.
const OPENS: [(&str, &str); 3] = [
    (AMATEUR, "Amateur bands"),
    ("broadcast", "Radio stations"),
    ("cb", "CB"),
];

const CLOUDFLARE: &str = "cloudflare";
const OTHERS: &str = "dyndns2";
/// Who keeps the name at the address of the home: as the station calls it, on the screen, and where one gets a name.
const SERVICES: [(&str, &str, &str); 5] = [
    ("none", "No service", ""),
    ("duckdns", "DuckDNS", "https://www.duckdns.org/"),
    ("desec", "deSEC", "https://desec.io/"),
    (CLOUDFLARE, "Cloudflare", "https://dash.cloudflare.com/"),
    (OTHERS, "Others", ""),
];

#[derive(Default)]
pub struct PublicPage {
    /// As it will be after a restart.
    on: bool,
    open: Vec<String>,
    /// One of `SERVICES`.
    service: String,
    encrypted: bool,
    ipv6: bool,
    hidden: bool,
}

/// Whole numbers without a point.
fn khz(value: &Value) -> String {
    value.as_f64().map(|v| v.to_string()).unwrap_or_default()
}

/// 1 234 567 bytes are "1.2 MB".
fn size(bytes: f64) -> String {
    match bytes {
        b if b >= 1e9 => format!("{:.1} GB", b / 1e9),
        b => format!("{:.1} MB", b / 1e6),
    }
}

fn hours(seconds: f64) -> String {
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
            let value = &settings[key];
            let text = value.as_str().map(String::from);
            let text = text.or(value.as_i64().map(|n| n.to_string()));
            fill(name, text.unwrap_or_default());
        }
        let domain = &settings["domain"];
        for (name, key) in [(NAME, "name"), (USER, "user"), (SERVER, "server")] {
            fill(name, domain[key].as_str().unwrap_or_default().into());
        }
        let outside = domain["outside"].as_u64();
        fill(OUTSIDE, outside.map(|p| p.to_string()).unwrap_or_default());
        fill(TOKEN, String::new());
        fill(SITES, told_sites(&settings["sites"]));
        let band = &settings["band"][0];
        fill(MIDDLE, khz(&band["center"]));
        fill(START, khz(&band["frequency"]));
        // The first time there is something to begin with.
        if !settings["band"].is_array() {
            let own = [(CALLSIGN, "Callsign"), (LOCATOR, "Grid locator")];
            for (name, from) in own {
                let text = self.text(from).trim().to_string();
                self.texts.insert(name, text);
            }
        }
        let open = settings["open"].as_array();
        let open = open.map(|all| all.iter().filter_map(|w| w.as_str().map(String::from)));
        self.manage.page = PublicPage {
            on: told["on"] == true,
            open: open.map_or_else(|| vec![AMATEUR.into()], Iterator::collect),
            service: domain["service"].as_str().unwrap_or("none").into(),
            encrypted: domain["certificate"] == true,
            ipv6: domain["ipv6"] == true,
            hidden: domain["hidden"] == true,
        };
    }

    fn use_page_band(&mut self, band: &Band) {
        self.texts.insert(MIDDLE, band.center.to_string());
        self.texts.insert(START, band.start.to_string());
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
    fn typed_page(&self) -> Result<Value, String> {
        let number = |name: &'static str| -> Result<Option<f64>, String> {
            let text = self.text(name).trim().replace(',', ".");
            match text.is_empty() {
                true => Ok(None),
                false => match text.parse::<f64>() {
                    Ok(number) if number > 0.0 => Ok(Some(number)),
                    _ => Err(format!("“{text}” is no frequency")),
                },
            }
        };
        let mut with = json!({"on": self.manage.page.on, "open": self.manage.page.open});
        for (name, _, key, _) in FIELDS {
            with[key] = json!(self.text(name).trim());
        }
        let places = self.text(PLACES).trim();
        if !places.is_empty() {
            let places = places.parse::<u32>().ok().filter(|p| *p > 0);
            with["listeners"] = json!(places.ok_or("The number of listeners is no whole number")?);
        }
        let Some(center) = number(MIDDLE)? else {
            return match self.manage.page.on {
                true => Err("Choose a band for your visitors first".into()),
                false => Ok(json!({"on": false})),
            };
        };
        with["domain"] = self.typed_domain()?;
        with["sites"] = typed_sites(self.text(SITES))?;
        let start = number(START)?;
        let mut first = json!({"center": center, "frequency": start});
        if let Some(known) = BANDS.iter().find(|b| b.center == center) {
            first["name"] = json!(known.name);
            first["width"] = json!(known.width);
            // Whoever begins elsewhere gets what is usual there.
            let is_there = start == Some(known.start);
            first["mode"] = if is_there {
                json!(known.mode)
            } else {
                Value::Null
            };
        } else {
            let told = self
                .told()
                .map(|t| &t.0["station"]["page"]["settings"]["band"][0]);
            if told.is_none_or(|t| t["center"].as_f64() != Some(center)) {
                (first["name"], first["mode"]) = (Value::Null, Value::Null);
            }
        }
        // The other bands stay as they are.
        let told = self
            .told()
            .map(|t| &t.0["station"]["page"]["settings"]["band"]);
        let others = told
            .and_then(|b| b.as_array())
            .map_or(0, |b| b.len().saturating_sub(1));
        let bands = std::iter::once(first).chain((0..others).map(|_| json!({})));
        with["band"] = bands.collect();
        Ok(with)
    }

    pub fn save_page(&mut self) {
        match self.typed_page() {
            Ok(with) => self.ask_away("The station starts again", "page", with),
            Err(why) => self.say(why),
        }
    }

    /// The address for visitors in the same network.
    fn page_link(&self, told: &Value) -> Option<String> {
        let port = told["port"].as_u64()?;
        let place = self.away.place.as_ref()?;
        let host = place.split_once("://").map_or(place.as_str(), |p| p.1);
        let host = host.rsplit_once(':').map_or(host, |h| h.0);
        Some(format!("http://{host}:{port}/"))
    }

    /// The name on the internet and who keeps it up.
    fn domain_lines(&self, told: &Value, cx: &mut Context<Self>) -> Div {
        let page = &self.manage.page;
        let line = || row().w_full().flex_wrap().items_start().gap(px(8.0));
        let field = |s: &Self, name, hint, cx: &mut Context<Self>| {
            column()
                .flex_1()
                .min_w(px(180.0))
                .gap(px(4.0))
                .child(s.label(name, name, cx))
                .child(s.field(name, hint, cx))
        };
        let services = SERVICES.iter().enumerate().map(|(i, (word, label, _))| {
            let on = page.service == *word;
            button(("name service", i), *label, on)
                .flex_none()
                .h(px(tap(32.0)))
                .pressed(on)
                .on_click(Self::act(cx, move |s| {
                    s.manage.page.service = (*word).into();
                    // It belongs to the other one.
                    s.texts.insert(TOKEN, String::new());
                }))
        });
        let services: Vec<_> = services.collect();
        let site = SERVICES.iter().find(|s| s.0 == page.service);
        let site = site.map_or("", |s| s.2);
        let has_token = told["settings"]["domain"]["has_token"] == true
            && told["settings"]["domain"]["service"] == page.service;
        let token_hint = if has_token {
            "The station has one"
        } else {
            "From the page of the service"
        };
        let (is_none, is_other) = (page.service == "none", page.service == OTHERS);
        let switches = [
            (ENCRYPTED, page.encrypted, true),
            ("IPv6", page.ipv6, true),
            (HIDDEN, page.hidden, page.service == CLOUDFLARE),
        ];
        let switches = switches.into_iter().enumerate().filter(|(_, s)| s.2);
        let switches = switches.map(|(i, (label, on, _))| {
            button(("name switch", i), label, on)
                .flex_none()
                .h(px(tap(32.0)))
                .pressed(on)
                .on_click(Self::act(cx, move |s| {
                    let page = &mut s.manage.page;
                    match label {
                        ENCRYPTED => page.encrypted = !on,
                        HIDDEN => page.hidden = !on,
                        _ => page.ipv6 = !on,
                    }
                }))
        });
        let switches: Vec<_> = switches.collect();
        column()
            .w_full()
            .gap(px(8.0))
            .child(self.label(NAME, NAME, cx))
            .child(
                line()
                    .children(services)
                    .children((!site.is_empty()).then(|| {
                        button("get a name", "Get a name", false)
                            .flex_none()
                            .h(px(tap(32.0)))
                            .on_click(Self::act(cx, move |s| s.shared.open = Some(site.into())))
                    })),
            )
            .child(
                line()
                    .child(
                        column()
                            .flex_1()
                            .min_w(px(180.0))
                            .gap(px(4.0))
                            .child(self.label("Name", NAME, cx))
                            .child(self.field(NAME, "Such as q0abc.duckdns.org", cx)),
                    )
                    .children(
                        is_other.then(|| field(self, SERVER, "Such as dynupdate.no-ip.com", cx)),
                    )
                    .children(is_other.then(|| field(self, USER, "", cx)))
                    .children((!is_none).then(|| field(self, TOKEN, token_hint, cx)))
                    .child(field(self, OUTSIDE, "Such as 443", cx)),
            )
            .child(line().children(switches))
            .children(Self::domain_state(&told["domain"]))
    }

    /// How it goes with the name and its certificate.
    fn domain_state(domain: &Value) -> Vec<Div> {
        let mut lines = Vec::new();
        let own = ["ipv4", "ipv6"].map(|kind| domain[kind].as_str());
        let own: Vec<&str> = own.into_iter().flatten().collect();
        if !own.is_empty() {
            lines.push(format!("The name leads to {}", raw(own.join(", "))));
        }
        let certificate = &domain["certificate"];
        if let Some(until) = certificate["until"].as_f64() {
            lines.push(format!("Encrypted, renewed before {}", date_at(until)));
        }
        for problem in [&domain["problem"], &certificate["problem"]] {
            lines.extend(problem.as_str().map(String::from));
        }
        lines.into_iter().map(dim).collect()
    }

    fn ask_to_move_in(&mut self, what: &'static str) {
        let said = match what {
            "move_in" => {
                "The station starts again. Stop the other program, then switch the public page on"
            }
            _ => "The station has looked. Nothing is changed yet",
        };
        let with = json!({"folder": self.text(FOLDER).trim()});
        self.ask_away(said, what, with);
    }

    /// Takes over the settings of another program that shows a radio in the browser.
    fn move_in_lines(&self, moving: &Value, cx: &mut Context<Self>) -> Div {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
        let list = |name: &str| moving[name].as_array().cloned().unwrap_or_default();
        let found = moving["program"].as_str().map(|program| {
            let bands = list("bands");
            let has_bands = !bands.is_empty();
            let bands = bands.iter().map(|band| {
                let half = band["width"].as_f64().unwrap_or(0.0) / 2.0;
                let center = band["center"].as_f64().unwrap_or(0.0);
                let ends = format!("{:.0} to {:.0} kHz", center - half, center + half);
                two_lines(
                    raw(text(&band["name"])),
                    format!("{ends}, {}", raw(text(&band["radio"]))),
                )
            });
            let names = moving["labels"].as_u64().filter(|n| *n > 0);
            let notes = list("notes").into_iter().map(|note| {
                let line = text(&note["text"]).replace("{}", &text(&note["with"]));
                dim(line)
            });
            column()
                .w_full()
                .gap(px(6.0))
                .child(dim(format!(
                    "{} in {}",
                    raw(program),
                    raw(text(&moving["file"]))
                )))
                .children(bands)
                .children(names.map(|n| dim(format!("{n} names of frequencies"))))
                .children((moving["has_logo"] == true).then(|| dim("Its logo comes along")))
                .children(notes)
                .children(has_bands.then(|| {
                    row().w_full().child(
                        button("move in", "Take it over and restart", false)
                            .flex_none()
                            .on_click(Self::act(cx, |s| s.ask_to_move_in("move_in"))),
                    )
                }))
        });
        column()
            .w_full()
            .gap(px(8.0))
            .child(self.label(MOVE_IN, MOVE_IN, cx))
            .child(
                row()
                    .w_full()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w_0().child(self.field(
                        FOLDER,
                        "Empty looks in the usual places",
                        cx,
                    )))
                    .child(
                        button("look to move in", "Look for it", false)
                            .flex_none()
                            .on_click(Self::act(cx, |s| s.ask_to_move_in("look_to_move_in"))),
                    ),
            )
            .children(found)
    }

    fn listener(i: usize, told: &Value, cx: &mut Context<Self>) -> Div {
        let address = told["address"].as_str().unwrap_or_default();
        let since = crate::cluster::age(now() - told["since"].as_f64().unwrap_or(0.0));
        let does = match (told["frequency"].as_f64(), told["mode"].as_str()) {
            (Some(hz), Some(mode)) if told["sound"] == true => {
                format!("{:.1} kHz {mode}", hz / 1e3)
            }
            _ => "Only looks".to_string(),
        };
        let id = told["id"].clone();
        let from = match told["site"].as_str() {
            Some(site) => format!("{address} · {} · {since}", raw(site)),
            None => format!("{address} · {since}"),
        };
        row()
            .w_full()
            .gap(px(8.0))
            .child(two_lines(does, raw(from)))
            .child(
                button(("block listener", i), "Block for a day", false)
                    .flex_none()
                    .named(format!("Block for a day, {}", raw(address)))
                    .on_click(Self::act(cx, move |s| {
                        let with = json!({"whom": id, "hours": 24});
                        s.ask_away("Nobody gets in from there now", "block", with);
                    })),
            )
    }

    fn blocked(i: usize, told: &Value, cx: &mut Context<Self>) -> Div {
        let address = told["address"].as_str().unwrap_or_default().to_string();
        let until = told["until"].as_f64();
        let words = until.map_or("Blocked for good".to_string(), |until| {
            format!(
                "Blocked until {} {} UTC",
                date_at(until),
                &clock_at(until)[..5]
            )
        });
        let shown = raw(&address);
        let (always, allowed) = (address.clone(), address);
        row()
            .w_full()
            .gap(px(8.0))
            .child(two_lines(shown.clone(), words))
            .children(until.map(|_| {
                button(("block always", i), "For good", false)
                    .flex_none()
                    .named(format!("Block for good, {shown}"))
                    .on_click(Self::act(cx, move |s| {
                        let with = json!({"whom": always});
                        s.ask_away("Nobody gets in from there now", "block", with);
                    }))
            }))
            .child(
                button(("allow again", i), "Let in again", false)
                    .flex_none()
                    .named(format!("Let in again, {shown}"))
                    .on_click(Self::act(cx, move |s| {
                        let with = json!({"address": allowed});
                        s.ask_away("The station lets this address in again", "allow", with);
                    })),
            )
    }

    /// Who is there now, and how much the page is used.
    fn page_use(told: &Value, cx: &mut Context<Self>) -> Div {
        let list = |name: &str| told[name].as_array().cloned().unwrap_or_default();
        let here = list("listeners");
        let count = format!("{} of {} places taken", here.len(), told["places"]);
        let here: Vec<Div> = (here.iter().enumerate())
            .map(|(i, l)| Self::listener(i, l, cx))
            .collect();
        let blocked: Vec<Div> = (list("blocked").iter().enumerate())
            .map(|(i, b)| Self::blocked(i, b, cx))
            .collect();
        let days = list("days");
        let line = |name: &'static str, days: &[Value]| {
            let sum = |key: &str| -> f64 { days.iter().filter_map(|d| d[key].as_f64()).sum() };
            let most = days.iter().filter_map(|d| d["most"].as_u64()).max();
            row()
                .w_full()
                .gap(px(10.0))
                .text_size(px(small()))
                .child(dim(name).flex_none().w(px(110.0)))
                .child(div().flex_1().min_w_0().child(format!(
                    "{} visits, {} heard, at most {} at once, {} sent",
                    sum("visits"),
                    hours(sum("heard")),
                    most.unwrap_or(0),
                    size(sum("bytes")),
                )))
        };
        column()
            .w_full()
            .gap(px(8.0))
            .child(dim(count))
            .children(here)
            .children(blocked)
            .children(days.first().map(|d| line("Today", std::slice::from_ref(d))))
            .children((days.len() > 1).then(|| line("Last 30 days", &days[..days.len().min(30)])))
    }

    /// The whole part of the page. Nothing for a station that cannot have one.
    pub fn page_lines(&self, told: &Value, moving: &Value, cx: &mut Context<Self>) -> Option<Div> {
        if !told.is_object() {
            return None;
        }
        let is_on = told["on"] == true;
        let near = is_on.then(|| self.page_link(told)).flatten();
        let far = told["domain"]["link"].as_str().map(String::from);
        let has_both = near.is_some() && far.is_some();
        let near_line = near.clone().filter(|_| has_both);
        let near_line = near_line.map(|near| dim(format!("In your own network: {}", raw(near))));
        let link = far.filter(|_| is_on).or(near);
        let widgets = link.as_ref().map(|link| format!("{link}widgets"));
        let has_settings = told["settings"].is_object();
        let on = self.manage.page.on;
        let head = row()
            .w_full()
            .gap(px(8.0))
            .children(has_settings.then(|| {
                button("public page", "Public page", on)
                    .flex_none()
                    .pressed(on)
                    .on_click(Self::act(cx, |s| s.manage.page.on = !s.manage.page.on))
            }))
            .child(div().flex_1().min_w_0().child(match &link {
                Some(link) => dim(SharedString::from(link.clone())),
                None => dim(
                    "Everybody can listen in a browser, without a password and without this app",
                ),
            }))
            .children(link.map(|link| {
                let copied = link.clone();
                row()
                    .flex_none()
                    .gap(px(6.0))
                    .child(
                        button("open public page", "Open", MAIN)
                            .on_click(Self::act(cx, move |s| s.shared.open = Some(link.clone()))),
                    )
                    .child(
                        button("copy public page", "Copy address", false).on_click(Self::act(
                            cx,
                            move |s| {
                                s.copy = Some(copied.clone());
                                s.say("The address is copied");
                            },
                        )),
                    )
            }));
        let page = column()
            .w_full()
            .gap(px(8.0))
            .child(self.label(PAGE, PAGE, cx))
            .child(head)
            .children(near_line)
            .children(widgets.map(|widgets| {
                let on_websites = "A player, a card or a badge for other websites";
                row()
                    .w_full()
                    .gap(px(8.0))
                    .child(dim(on_websites).flex_1().min_w_0())
                    .child(
                        button("open widgets", "Widgets", false)
                            .flex_none()
                            .on_click(Self::act(cx, move |s| {
                                s.shared.open = Some(widgets.clone());
                            })),
                    )
            }));
        let page = page.children(is_on.then(|| Self::page_use(told, cx)));
        if !has_settings {
            return Some(page);
        }
        if !(on || is_on) {
            return Some(page.child(self.move_in_lines(moving, cx)));
        }
        let field = |s: &Self, name, label: &'static str, hint, cx: &mut Context<Self>| {
            column()
                .flex_1()
                .min_w(px(180.0))
                .gap(px(4.0))
                .child(s.label(label, name, cx))
                .child(s.field(name, hint, cx))
        };
        let middle = self
            .text(MIDDLE)
            .trim()
            .replace(',', ".")
            .parse::<f64>()
            .ok();
        let bands = BANDS.iter().enumerate().map(|(i, band)| {
            let on = middle.is_some_and(|m| (m - band.center).abs() < 100.0);
            button(("public band", i), raw(band.name), on)
                .flex_none()
                .h(px(tap(32.0)))
                .pressed(on)
                .on_click(Self::act(cx, move |s| s.use_page_band(band)))
        });
        let bands: Vec<_> = bands.collect();
        // Some owners have a word for another part of the world.
        let is_open = |word: &str| {
            let mut open = self.manage.page.open.iter();
            open.any(|w| w == word || word == AMATEUR && w.starts_with(AMATEUR))
        };
        let opens = OPENS.iter().enumerate().map(|(i, (word, label))| {
            let on = is_open(word);
            button(("public open", i), *label, on)
                .flex_none()
                .h(px(tap(32.0)))
                .pressed(on)
                .on_click(Self::act(cx, move |s| {
                    let open = &mut s.manage.page.open;
                    match on {
                        true => open
                            .retain(|w| w != word && !(*word == AMATEUR && w.starts_with(AMATEUR))),
                        false => open.push((*word).into()),
                    }
                }))
        });
        let opens: Vec<_> = opens.collect();
        let line = || row().w_full().flex_wrap().items_start().gap(px(8.0));
        let fields: Vec<Div> = FIELDS
            .iter()
            .map(|(name, label, _, hint)| field(self, name, label, hint, cx))
            .collect();
        Some(
            page.child(line().children(bands))
                .child(
                    line()
                        .child(field(self, MIDDLE, "Middle in kHz", "Such as 7105", cx))
                        .child(field(
                            self,
                            START,
                            "Visitors begin at, in kHz",
                            "Such as 7090",
                            cx,
                        )),
                )
                .child(self.label(OPEN, OPEN, cx))
                .child(line().children(opens))
                .child(line().children(fields))
                .child(line().child(field(
                    self,
                    SITES,
                    SITES,
                    "Such as club.example 5, school.example",
                    cx,
                )))
                .child(self.domain_lines(told, cx))
                .child(
                    row().w_full().child(
                        button("save public page", "Save and restart", false)
                            .flex_none()
                            .named("Save the public page and restart")
                            .on_click(Self::act(cx, Self::save_page)),
                    ),
                )
                .child(self.move_in_lines(moving, cx)),
        )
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
            "allow" => {
                let address = given["address"].as_str().ok_or("This needs the address")?;
                let said = "The station lets this address in again";
                self.ask_away(said, "allow", json!({"address": address}));
            }
            _ => {
                return Err("action is list, set, block, allow, look_to_move_in or move_in".into());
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
                "password = \"abcd-efgh-ijkm\"\n[public]\n[[public.band]]\ncenter = {}\nwidth = {}\nfrequency = {}\nmode = \"{}\"",
                band.center, band.width, band.start, band.mode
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
    fn numbers_are_short() {
        assert_eq!(size(1_234_567.0), "1.2 MB");
        assert_eq!(size(2.5e9), "2.5 GB");
        assert_eq!(hours(5400.0), "1:30 h");
        assert_eq!(khz(&json!(7100)), "7100");
        assert_eq!(khz(&json!(7090.5)), "7090.5");
    }
}
