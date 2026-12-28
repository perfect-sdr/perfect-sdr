// SPDX-License-Identifier: MPL-2.0

//! Which bands there are for this person: the buttons, the strip above the spectrum, the mode that belongs to a place,
//! and where nothing may be sent.
//!
//! A [`Layout`] comes from the app (the regions of the IARU and the licences of some countries) or was made here. By
//! itself it is that of the region where the station is. [`shown`] has its bands, and [`Station::go_to_band`] goes to
//! one: each band remembers three places, and pressing it again goes to the next of them.

mod layout;
mod page;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;

use gpui::SharedString;
use perfect_sdr_engine::{Tape, play};
use perfect_sdr_entity::Place;
use perfect_sdr_orbit::Location;
use serde_json::{Value, json};

pub use layout::{Band, Layout, Use, mode_named, read_parts, shipped};
pub use page::TYPED;

use crate::choice::At;
use crate::dialogs::Item;
use crate::picked::Picked;
use crate::records::FileWish;
use crate::scope::Part;
use crate::station::*;
use crate::transceiver;
use crate::words::raw;

/// The page of the settings.
pub const PAGE: &str = "Bands";
/// The name of the chosen layout. Nothing is that of the region.
pub const CHOSEN: &str = "Band layout";
/// The layouts that were made here, as a list of texts.
pub const OWN: &str = "Own band layouts";
/// The places that were heard last on each band.
pub const PLACES: &str = "Places on the bands";
pub const AUTO: &str = "Mode by itself";
pub const INSIDE: &str = "Send only inside the bands";
pub const SOUND: &str = "Sound outside the bands";
pub const SOUNDS: &[&str] = &["Off", "Tone", FILE];
const FILE: &str = "Own file";
pub const SOUND_FILE: &str = "File for that sound";
/// What the settings show for the layout that chooses itself.
pub const BY_ITSELF: &str = "By itself";
pub const OUTSIDE: &str = "Outside the bands";

/// A jump to a new place needs so many ticks to reach a transceiver that follows.
const JUMP: u64 = 200;
/// Whoever turns the dial across an edge back and forth hears the sound not more often than this, in ticks.
const QUIET: u64 = 60;

pub const HELP: &[(&str, &str)] = &[
    (
        CHOSEN,
        "Which bands have a button, what is written in the strip above the spectrum, and where you may send. By itself it is the plan of the IARU region of your locator or callsign. Copy a layout to change it.",
    ),
    (
        AUTO,
        "Sets the mode when you tune into another part of a band, as the band plan has it: Morse code, digital modes or voice. A mode that you choose stays until the next part.",
    ),
    (
        INSIDE,
        "Nothing is sent where the chosen band layout has no band, neither with a transceiver nor with a radio that transmits. A transceiver that does not tell its frequency cannot be checked.",
    ),
    (
        SOUND,
        "Is heard once when you tune out of the bands of the layout.",
    ),
    (
        SOUND_FILE,
        "A short WAV or FLAC file that is played instead of the tone.",
    ),
    (
        "Bands of the layout",
        "The arrows change the order, and the tick says whether a band has a button. In a band without a tick nothing is sent.",
    ),
    (
        "Parts of the band",
        "What each part is for, in kHz: 7000-7040 CW, 7040-7050 Digital, 7050-7200 All. Possible are CW, Digital, All, Beacons, Satellites, FM and Closed, and behind it a mode.",
    ),
    (
        "Bands tab",
        "Goes to a band. Each band remembers three places with their mode: press again to go to the next one.",
    ),
];

pub const OPTIONS: [(&str, &str); 1] = [(SOUND, SOUNDS[0])];

/// The texts of this part, empty at first.
pub fn texts() -> impl Iterator<Item = (&'static str, String)> {
    let all = [CHOSEN, OWN, PLACES, SOUND_FILE].into_iter().chain(TYPED);
    all.map(|name| (name, String::new()))
}

/// The page of the settings.
pub fn settings() -> Vec<(&'static str, Item)> {
    vec![
        (CHOSEN, Item::Bands),
        ("While tuning", Item::Heading),
        (AUTO, Item::Check),
        (INSIDE, Item::Check),
        (SOUND, Item::Options),
        (
            SOUND_FILE,
            Item::State(Station::outside_sound_words, |_| {
                Some(("Choose", |s| {
                    s.file_wish = Some(FileWish::Read(Picked::BandSound))
                }))
            }),
        ),
        (
            "Try the sound",
            Item::State(|_| String::new(), |_| Some(("Test", Station::try_outside))),
        ),
    ]
}

/// A frequency and the name of its mode, which for a transceiver may be one of its own.
type Spot = (f64, String);

#[derive(Clone, Default)]
struct Stack {
    now: usize,
    places: Vec<Spot>,
}

/// Where a receiver or the transceiver was at the last look.
#[derive(Clone, PartialEq)]
struct Seen {
    /// The receiver, or `None` for the transceiver.
    who: Option<u64>,
    hz: f64,
    /// Band and beginning of its part.
    part: Option<(String, u64)>,
    outside: bool,
}

/// What decides which layout counts.
#[derive(Clone, PartialEq)]
struct Reasons([String; 4]);

#[derive(Default)]
pub struct Bands {
    active: RefCell<Option<(Reasons, Rc<Layout>)>>,
    /// By the name of the band, and with "radio " in front for the transceiver.
    stacks: BTreeMap<String, Stack>,
    /// The text they were read from or written to.
    kept: String,
    changed: bool,
    /// The band whose button was pressed last, for a receiver and for the transceiver. Bands can lie in each other.
    pressed: [Option<String>; 2],
    seen: [Option<Seen>; 2],
    /// Where something else than the dial went, and when.
    jumped: Option<(f64, u64)>,
    sound: Option<Tape>,
    sounded: u64,
    /// How often the sound was played, for the tests.
    pub sounds: u32,
    page: page::Page,
}

/// The bands with a button, in their order.
pub fn shown(station: &Station) -> Vec<Band> {
    let layout = station.band_layout();
    layout.bands.iter().filter(|b| b.on).cloned().collect()
}

/// The region of the IARU at a place, as far as its borders are simple.
fn region_at(place: Location) -> Option<u8> {
    let (north, east) = (place.latitude, place.longitude);
    // Between two points, how far east the border is at this latitude. It is the shortest way on the globe.
    let line = |a: (f64, f64), b: (f64, f64)| {
        let (mut from, mut to) = (a.1, b.1);
        let height = |east: f64| {
            let part = |p: (f64, f64), other: f64| {
                p.0.to_radians().tan() * (east - other).to_radians().sin()
            };
            let whole = (b.1 - a.1).to_radians().sin();
            ((part(b, a.1) - part(a, b.1)) / whole).atan().to_degrees()
        };
        for _ in 0..30 {
            let middle = (from + to) / 2.0;
            if (height(middle) > north) == (a.0 > b.0) {
                from = middle;
            } else {
                to = middle;
            }
        }
        from
    };
    // The line through the Atlantic.
    let atlantic = match north {
        n if n > 72.0 => -10.0,
        n if n > 40.0 => line((72.0, -10.0), (40.0, -50.0)),
        n if n > -10.0 => line((40.0, -50.0), (-10.0, -20.0)),
        _ => -20.0,
    };
    // The one through the Pacific, counted from 180 degrees west.
    let pacific = match north {
        n if n > 65.5 => -169.0,
        n if n > 50.0 => line((65.5, -169.0), (50.0, -195.0)),
        n if n > 10.0 => line((50.0, -195.0), (10.0, -170.0)),
        _ => -120.0,
    };
    let west = if east > 160.0 { east - 360.0 } else { east };
    if (pacific..atlantic).contains(&west) {
        return Some(2);
    }
    if west < pacific {
        return Some(3);
    }
    match (north, east) {
        (_, e) if (atlantic..34.0).contains(&e) => Some(1),
        (n, _) if n > 56.0 => Some(1),
        (n, e) if n < 5.0 && e > 60.0 => Some(3),
        (_, e) if e > 120.0 && north < 40.0 => Some(3),
        // The border follows those of countries here.
        _ => None,
    }
}

/// The region of a country.
fn region_of(place: &Place) -> u8 {
    /// In Asia, but in Region 1.
    const FIRST: [&str; 25] = [
        "TA", "4X", "OD", "YK", "JY", "YI", "9K", "HZ", "7O", "A4", "A6", "A7", "A9", "5B", "ZC4",
        "EK", "4J", "4L", "UN", "EX", "EY", "EZ", "UK", "UA9", "JT",
    ];
    /// In the Pacific, but in Region 2.
    const SECOND: [&str; 4] = ["KH6", "KH7K", "KH4", "KH3"];
    let prefix = place.entity.prefix.trim_start_matches('*');
    match place.continent {
        _ if FIRST.contains(&prefix) => 1,
        _ if SECOND.contains(&prefix) => 2,
        "EU" | "AF" => 1,
        "NA" | "SA" => 2,
        _ => 3,
    }
}

/// How far a signal reaches from the frequency that the radio shows, in Hz.
fn reach(like: Option<perfect_sdr_rig::Mode>, name: &str, hz: f64) -> (f64, f64) {
    use perfect_sdr_rig::Mode;
    // Most digital modes are somewhere in the sound; below the usual bands nothing else is sent in a sideband.
    let data = is_data(name) || hz < 500e3;
    match like {
        Some(Mode::Usb) if data => (hz + 1.4e3, hz + 1.6e3),
        Some(Mode::Lsb) if data => (hz - 1.6e3, hz - 1.4e3),
        Some(Mode::Usb) => (hz + 200.0, hz + 2.8e3),
        Some(Mode::Lsb) => (hz - 2.8e3, hz - 200.0),
        Some(Mode::Am) => (hz - 3e3, hz + 3e3),
        Some(Mode::Fm | Mode::Wfm) => (hz - 6e3, hz + 6e3),
        Some(Mode::Cw) | None => (hz - 100.0, hz + 100.0),
    }
}

/// Whether this is a mode for the sound of a computer, by the names that radios have for it.
fn is_data(name: &str) -> bool {
    let name = name.to_uppercase();
    ["DATA", "DIG", "PKT", "-D", "RTTY", "FSK", "PSK"]
        .iter()
        .any(|part| name.contains(part))
}

/// The mode of this radio for digital modes in the upper sideband.
fn data_mode(modes: &[String]) -> Option<&String> {
    let usual = [
        "USB-D", "USB-D1", "DATA-U", "DATA-USB", "PKTUSB", "DIGU", "DIG-U", "DIGI-U", "DATA", "DIG",
    ];
    usual
        .iter()
        .find_map(|name| modes.iter().find(|m| m.eq_ignore_ascii_case(name)))
}

fn index(radio: bool) -> usize {
    usize::from(radio)
}

fn key(name: &str, radio: bool) -> String {
    match radio {
        true => format!("radio {name}"),
        false => name.into(),
    }
}

fn read_stacks(text: &str) -> BTreeMap<String, Stack> {
    let all: Value = serde_json::from_str(text).unwrap_or_default();
    let spot = |v: &Value| {
        let hz = v[0].as_f64().filter(|hz| (1e3..=1e12).contains(hz))?;
        Some((hz, v[1].as_str()?.to_string()))
    };
    let stack = |v: &Value| Stack {
        now: v["now"].as_u64().unwrap_or(0) as usize % 3,
        places: v["places"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(spot)
            .collect(),
    };
    let all = all.as_object().into_iter().flatten();
    all.map(|(name, v)| (name.clone(), stack(v)))
        .filter(|(_, s)| s.places.len() == 3)
        .collect()
}

fn write_stacks(stacks: &BTreeMap<String, Stack>) -> String {
    let all = stacks
        .iter()
        .map(|(name, s)| (name.clone(), json!({"now": s.now, "places": s.places})));
    Value::Object(all.collect()).to_string()
}

/// Two short notes, the lower one last.
fn tone() -> perfect_sdr_engine::AudioReceiver {
    let rate = perfect_sdr_dsp::AUDIO_RATE as f32;
    let length = (rate * 0.12) as usize;
    let (mut sound, receiver) = rtrb::RingBuffer::new(length * 2);
    for pitch in [660.0, 440.0] {
        for i in 0..length {
            let edge = (i.min(length - i) as f32 / (rate * 0.01)).min(1.0);
            let wave = (std::f32::consts::TAU * pitch * i as f32 / rate).sin();
            _ = sound.push(wave * edge * 0.2);
        }
    }
    receiver
}

impl Station {
    // Layouts

    pub fn own_band_layouts(&self) -> Vec<Layout> {
        let all: Vec<String> = serde_json::from_str(self.text(OWN)).unwrap_or_default();
        all.iter().filter_map(|t| Layout::read(t).ok()).collect()
    }

    /// The region of the station, if anything tells it.
    pub fn band_region(&self) -> Option<u8> {
        let place = Location::from_grid(self.text("Grid locator").trim());
        place.and_then(region_at).or_else(|| {
            let call = self.text("Callsign").trim();
            let countries = self.countries();
            let found = countries.find(call).filter(|_| !call.is_empty());
            found.as_ref().map(region_of)
        })
    }

    /// The layout that counts.
    pub fn band_layout(&self) -> Rc<Layout> {
        let reasons = [CHOSEN, OWN, "Grid locator", "Callsign"];
        let known = self.bands.active.borrow();
        if let Some((old, layout)) = known.as_ref()
            && (0..4).all(|i| old.0[i] == self.text(reasons[i]))
        {
            return layout.clone();
        }
        drop(known);
        let chosen = self.text(CHOSEN);
        let own = self.own_band_layouts();
        let named = own.iter().chain(shipped()).find(|l| l.name == chosen);
        let layout = named.unwrap_or_else(|| {
            let region = self.band_region().unwrap_or(1);
            &shipped()[usize::from(region) - 1]
        });
        let layout = Rc::new(layout.clone());
        let reasons = Reasons(reasons.map(|r| self.text(r).to_string()));
        *self.bands.active.borrow_mut() = Some((reasons, layout.clone()));
        layout
    }

    /// Whether the layout is one of the app that the person has not chosen.
    pub fn band_layout_is_by_itself(&self) -> bool {
        let chosen = self.text(CHOSEN);
        self.band_layout().name != chosen
    }

    /// By its name. Nothing, or "By itself", is that of the region.
    pub fn choose_band_layout(&mut self, name: &str) -> Result<(), String> {
        let name = name.trim();
        let chosen = match name.is_empty() || name.eq_ignore_ascii_case(BY_ITSELF) {
            true => String::new(),
            false => {
                let own = self.own_band_layouts();
                let mut all = own.iter().chain(shipped());
                let found = all.find(|l| l.name.eq_ignore_ascii_case(name));
                found
                    .ok_or(format!("There is no band layout \"{}\"", raw(name)))?
                    .name
                    .clone()
            }
        };
        self.texts.insert(CHOSEN, chosen);
        self.bands.page = Default::default();
        self.unsaved = true;
        Ok(())
    }

    fn keep_band_layouts(&mut self, all: &[Layout]) {
        let texts: Vec<String> = all.iter().map(Layout::text).collect();
        let text = match texts.is_empty() {
            true => String::new(),
            false => json!(texts).to_string(),
        };
        self.texts.insert(OWN, text);
        self.unsaved = true;
    }

    /// Puts an own layout in the place of the one with this name, or behind the others.
    pub fn save_band_layout(&mut self, old: Option<&str>, layout: Layout) -> Result<(), String> {
        let name = layout.name.trim().to_string();
        if name.is_empty() || name.contains(['\n', '\r']) || name.eq_ignore_ascii_case(BY_ITSELF) {
            return Err("The layout needs a name".into());
        }
        if let Some(problem) = layout.bands.iter().find_map(Band::problem) {
            return Err(problem);
        }
        if layout.bands.is_empty() {
            return Err("A layout needs at least one band".into());
        }
        let mut own = self.own_band_layouts();
        let place = own.iter().position(|l| Some(l.name.as_str()) == old);
        let mut others = own.iter().enumerate().filter(|(i, _)| Some(*i) != place);
        let taken = |l: &Layout| l.name.eq_ignore_ascii_case(&name);
        if others.any(|(_, l)| taken(l)) || shipped().iter().any(taken) {
            return Err(format!(
                "There is already a layout with the name {}",
                raw(&name)
            ));
        }
        let layout = Layout {
            name: name.clone(),
            ..layout
        };
        match place {
            Some(place) => own[place] = layout,
            None => own.push(layout),
        }
        self.keep_band_layouts(&own);
        if old.is_none() || old == Some(self.text(CHOSEN)) {
            self.texts.insert(CHOSEN, name);
        }
        Ok(())
    }

    /// Makes an own layout of the one that counts, and returns its name.
    pub fn copy_band_layout(&mut self, name: Option<&str>) -> Result<String, String> {
        let from = self.band_layout();
        let name = match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(name) => name.to_string(),
            None => self.free_layout_name(&format!("{}, copy", from.name)),
        };
        let bands = from.bands.clone();
        self.save_band_layout(
            None,
            Layout {
                name: name.clone(),
                bands,
            },
        )?;
        Ok(name)
    }

    /// A layout with a single band to begin with.
    pub fn new_band_layout(&mut self, name: Option<&str>) -> Result<String, String> {
        let name = match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(name) => name.to_string(),
            None => self.free_layout_name("My bands"),
        };
        let bands = self.band_layout().band("40 m").cloned();
        let bands = bands.or_else(|| shipped()[0].bands.first().cloned());
        let bands = bands.into_iter().collect();
        self.save_band_layout(
            None,
            Layout {
                name: name.clone(),
                bands,
            },
        )?;
        Ok(name)
    }

    fn free_layout_name(&self, wish: &str) -> String {
        let own = self.own_band_layouts();
        let taken = |n: &String| own.iter().chain(shipped()).any(|l| l.name == *n);
        let further = (2..).map(|i| format!("{wish} {i}"));
        let mut all = std::iter::once(wish.to_string()).chain(further);
        all.find(|n| !taken(n)).unwrap_or_default()
    }

    pub fn delete_band_layout(&mut self, name: &str) -> Result<String, String> {
        let mut own = self.own_band_layouts();
        let count = own.len();
        own.retain(|l| l.name != name);
        if own.len() == count {
            return Err("Only layouts that you made can be deleted".into());
        }
        self.keep_band_layouts(&own);
        if self.text(CHOSEN) == name {
            self.texts.insert(CHOSEN, String::new());
        }
        self.bands.page = Default::default();
        Ok(format!("{} is deleted", raw(name)))
    }

    /// Changes the chosen layout, which has to be an own one.
    pub fn change_bands(&mut self, change: impl FnOnce(&mut Vec<Band>)) -> Result<(), String> {
        let mut layout = (*self.band_layout()).clone();
        if !self.has_own_band_layout() {
            return Err("Copy this layout first. Those of the app stay as they are".into());
        }
        change(&mut layout.bands);
        let name = layout.name.clone();
        self.save_band_layout(Some(&name), layout)
    }

    /// Whether the layout that counts was made here.
    pub fn has_own_band_layout(&self) -> bool {
        let name = &self.band_layout().name;
        !shipped().iter().any(|l| l.name == *name)
    }

    pub fn import_band_layout(&mut self, text: &str) -> Result<String, String> {
        let mut layout = Layout::read(text)?;
        layout.name = self.free_layout_name(&layout.name);
        let name = layout.name.clone();
        self.save_band_layout(None, layout)?;
        Ok(name)
    }

    pub fn read_band_layout(&mut self, path: &Path) -> Result<String, String> {
        let text = crate::picked::text_of(path)?;
        let name = self.import_band_layout(&text)?;
        Ok(format!("{} is imported and in use", raw(name)))
    }

    // Where something is

    /// Frequency and mode of the receiver on the Listen screen, or of the transceiver.
    fn place_on_bands(&self, radio: bool) -> Option<(Option<u64>, Spot)> {
        if radio {
            let status = &self.transceiver.status;
            let connected = self.is_on(transceiver::SWITCH)
                && status.connection == perfect_sdr_rig::Connection::Connected;
            let hz = status.frequency.filter(|_| connected)?;
            let mode = status.mode.as_ref().map_or("", |m| m.name.as_str());
            return Some((None, (hz, mode.into())));
        }
        let rx = self.receiver()?;
        Some((Some(rx.id), (self.on_air(rx), rx.mode.label().into())))
    }

    /// The transceiver if it is meant or if there is nothing else.
    fn means_transceiver(&self, radio: bool) -> bool {
        radio || self.receiver().is_none() && self.place_on_bands(true).is_some()
    }

    /// Band and part where the receiver or the transceiver is, and whether that is outside of all bands.
    pub fn band_words(&self, radio: bool) -> Option<(SharedString, bool)> {
        let (_, (hz, _)) = self.place_on_bands(radio)?;
        let layout = self.band_layout();
        let Some(band) = layout.at(hz) else {
            return Some((OUTSIDE.into(), true));
        };
        let closed = band.segment(hz).is_some_and(|s| s.usage == Use::Closed);
        let words = match band.segment(hz) {
            Some(part) => format!("{}, {}", band.title(), part.usage.label()),
            None => band.title().into(),
        };
        Some((words.into(), closed))
    }

    /// Whether the button of this band is lit.
    pub fn is_on_band(&self, band: &Band, radio: bool) -> bool {
        let radio = self.means_transceiver(radio);
        let place = self.place_on_bands(radio);
        place.is_some_and(|(_, (hz, _))| {
            band.holds(hz)
                && match &self.bands.pressed[index(radio)] {
                    Some(name) if *name == band.name => true,
                    _ => self
                        .band_layout()
                        .at(hz)
                        .is_some_and(|b| b.name == band.name),
                }
        })
    }

    // Going to a band

    fn stack(&self, band: &Band, radio: bool) -> Stack {
        let known = self.bands.stacks.get(&key(&band.name, radio)).cloned();
        // A layout may have become narrower since.
        let known = known.filter(|s| s.places.iter().all(|p| band.holds(p.0)));
        known.unwrap_or_else(|| Stack {
            now: 0,
            places: band
                .places()
                .map(|(hz, mode)| (hz, mode.label().into()))
                .to_vec(),
        })
    }

    /// The three places of a band, and which one counts now.
    pub fn band_places(&self, band: &Band, radio: bool) -> (Vec<(f64, String)>, usize) {
        let stack = self.stack(band, radio);
        (stack.places, stack.now)
    }

    /// Goes to the last place on this band, or to the next of its three places if it is there already. With `radio`
    /// the transceiver itself goes, whatever the receiver does.
    pub fn go_to_band(&mut self, name: &str, radio: bool) -> Result<(), String> {
        let layout = self.band_layout();
        let band = layout
            .band(name)
            .ok_or(format!("There is no band \"{}\"", raw(name)))?;
        let radio = self.means_transceiver(radio);
        if !radio && !self.has_radio() {
            return Ok(());
        }
        let mut stack = self.stack(band, radio);
        if self.is_on_band(band, radio) {
            stack.now = (stack.now + 1) % stack.places.len();
        }
        let (hz, mode) = stack.places[stack.now].clone();
        self.bands.stacks.insert(key(&band.name, radio), stack);
        self.bands.pressed[index(radio)] = Some(band.name.clone());
        self.bands.changed = true;
        match radio {
            true => self.set_transceiver_place(hz, &mode),
            false => {
                self.jump_with(hz, mode_named(&mode).unwrap_or(band.mode));
                Ok(())
            }
        }
    }

    /// Goes to the next or the last band in the order of the layout.
    pub fn next_band(&mut self, step: isize, radio: bool) -> Result<(), String> {
        let all: Vec<Band> = shown(self).into_iter().filter(|b| !b.service).collect();
        if all.is_empty() {
            return Err("The layout has no band with a button".into());
        }
        let radio = self.means_transceiver(radio);
        let now = all.iter().position(|b| self.is_on_band(b, radio));
        let next = match now {
            Some(now) => (now as isize + step).rem_euclid(all.len() as isize) as usize,
            None => 0,
        };
        self.go_to_band(&all[next].name.clone(), radio)
    }

    /// Tunes the transceiver, with one of its own modes or one of ours.
    pub fn set_transceiver_place(&mut self, hz: f64, mode: &str) -> Result<(), String> {
        self.note_jump(hz);
        let own = &self.transceiver.status.portrait.modes;
        match own.iter().any(|m| m.eq_ignore_ascii_case(mode)) {
            true => {
                self.set_transceiver(Some(hz), None)?;
                self.set_transceiver_mode(mode)
            }
            false => self.set_transceiver(Some(hz), mode_named(mode)),
        }
    }

    /// Something else than the dial goes there with a mode of its own, which has to stay.
    pub fn note_jump(&mut self, hz: f64) {
        self.bands.jumped = Some((hz, self.ticks));
    }

    // Following

    /// Notes where things are, and does what belongs to a new part of a band. Runs all the time.
    pub fn follow_bands(&mut self) {
        if self.bands.kept != self.text(PLACES) && !self.bands.changed {
            // From the settings file.
            self.bands.kept = self.text(PLACES).into();
            self.bands.stacks = read_stacks(&self.bands.kept);
        }
        let jumped = self.bands.jumped.filter(|j| self.ticks < j.1 + JUMP);
        self.bands.jumped = jumped;
        for radio in [false, true] {
            self.at(At::On(Screen::Receive), |s| s.follow_place(radio));
        }
        if self.bands.changed {
            let text = write_stacks(&self.bands.stacks);
            self.bands.changed = false;
            self.bands.kept.clone_from(&text);
            self.texts.insert(PLACES, text);
            self.unsaved = true;
        }
        let ended = |t: &Tape| t.is_closed() || t.is_paused() || t.position() >= t.length();
        if self.bands.sound.as_ref().is_some_and(ended)
            && let Some(tape) = self.bands.sound.take()
        {
            tape.close();
        }
    }

    fn follow_place(&mut self, radio: bool) {
        // A scan goes everywhere, and nobody means it.
        let Some((who, spot)) = self
            .place_on_bands(radio)
            .filter(|_| radio || !self.is_scanning())
        else {
            self.bands.seen[index(radio)] = None;
            return;
        };
        let hz = spot.0;
        let layout = self.band_layout();
        let held = self.bands.pressed[index(radio)].as_deref();
        let held = held.and_then(|n| layout.band(n)).filter(|b| b.holds(hz));
        let band = held.or_else(|| layout.at(hz));
        self.bands.pressed[index(radio)] = band.map(|b| b.name.clone());
        if let Some(band) = band {
            let mut stack = self.stack(band, radio);
            let now = stack.now;
            if stack.places[now] != spot {
                stack.places[now] = spot;
                self.bands.stacks.insert(key(&band.name, radio), stack);
                self.bands.changed = true;
            }
        }
        // The part of a band counts, also if a service lies in it.
        let place = layout.at(hz);
        let part = place.map(|b| {
            let from = b.segment(hz).map_or(b.from, |s| s.from);
            (b.name.clone(), from as u64)
        });
        let seen = Seen {
            who,
            hz,
            part,
            outside: place.is_none(),
        };
        let before = self.bands.seen[index(radio)].replace(seen.clone());
        let Some(before) = before.filter(|b| b.who == seen.who && b.hz != seen.hz) else {
            return;
        };
        if seen.outside && !before.outside {
            self.sound_outside();
        }
        let jumped = self.bands.jumped;
        let jumped = jumped.is_some_and(|(to, _)| (to - hz).abs() < 1e3);
        if self.is_on(AUTO) && !jumped && before.part != seen.part {
            self.set_mode_of_plan(radio, hz, place);
        }
    }

    fn set_mode_of_plan(&mut self, radio: bool, hz: f64, band: Option<&Band>) {
        let Some((band, mode)) = band.and_then(|b| Some((b, b.mode_at(hz)?))) else {
            return;
        };
        if !radio {
            // The transceiver gets its mode below, and the receiver takes it from there.
            let led = self.option(transceiver::FOLLOW) != transceiver::FOLLOWS[0];
            let led = led && self.place_on_bands(true).is_some();
            if !led && self.receiver().is_some_and(|r| r.mode != mode) {
                self.set_mode(mode);
            }
            return;
        }
        let status = &self.transceiver.status;
        let modes = &status.portrait.modes;
        let digital = band.segment(hz).is_some_and(|s| s.usage == Use::Digital);
        let label = if mode == Mode::Nfm {
            "FM"
        } else {
            mode.label()
        };
        let plain = modes.iter().find(|m| m.eq_ignore_ascii_case(label));
        let wanted = data_mode(modes).filter(|_| digital).or(plain).cloned();
        let now = status.mode.as_ref().map(|m| m.name.as_str());
        let done = match &wanted {
            Some(name) if now == Some(name) => Ok(()),
            Some(name) => self.set_transceiver_mode(name),
            None => self.set_transceiver(None, Some(mode)),
        };
        self.or_say(done);
    }

    fn sound_outside(&mut self) {
        let kind = self.option(SOUND);
        if kind == SOUNDS[0] || self.ticks < self.bands.sounded + QUIET && self.bands.sounded > 0 {
            return;
        }
        self.bands.sounded = self.ticks;
        self.bands.sounds += 1;
        let result = self.play_outside(kind);
        self.or_say(result);
    }

    /// Lets the sound be heard, also from the settings.
    pub fn try_outside(&mut self) {
        let kind = match self.option(SOUND) {
            "Off" => "Tone",
            kind => kind,
        };
        let result = self.play_outside(kind);
        self.or_say(result);
    }

    fn play_outside(&mut self, kind: &str) -> Result<(), String> {
        let sound = match kind {
            FILE => {
                let path = self.text(SOUND_FILE).trim();
                if path.is_empty() {
                    return Err("Choose the file for the sound outside the bands".into());
                }
                let (tape, sound) = play(Path::new(path))
                    .map_err(|e| format!("The sound outside the bands cannot be played: {e}"))?;
                if let Some(old) = self.bands.sound.replace(tape) {
                    old.close();
                }
                sound
            }
            _ => tone(),
        };
        if let Some(audio) = self.audio.as_ref().filter(|_| !self.silent) {
            audio.add(sound);
        }
        Ok(())
    }

    fn outside_sound_words(&self) -> String {
        let name = Path::new(self.text(SOUND_FILE)).file_name();
        name.map_or("None".into(), |n| raw(n.to_string_lossy()).to_string())
    }

    pub fn use_outside_sound(&mut self, path: &Path) -> Result<String, String> {
        play(path)
            .map(|(tape, _)| tape.close())
            .map_err(|e| format!("This file cannot be played: {e}"))?;
        self.texts
            .insert(SOUND_FILE, path.to_string_lossy().into_owned());
        self.options.insert(SOUND, FILE);
        self.unsaved = true;
        self.try_outside();
        Ok("This sound is used outside the bands".into())
    }

    // Sending

    /// Whether something from `low` to `high` may be sent, as far as the band layout decides that. Everything that
    /// transmits asks here, for each radio in addition to its own rules.
    pub fn may_send(&self, low: f64, high: f64) -> Result<(), String> {
        if !self.is_on(INSIDE) {
            return Ok(());
        }
        let layout = self.band_layout();
        // Nobody has said where the station is, so any region will do.
        let anywhere = self.band_layout_is_by_itself() && self.band_region().is_none();
        let fits = match anywhere {
            true => shipped()[..3].iter().any(|l| l.allows(low, high)),
            false => layout.allows(low, high),
        };
        match fits {
            true => Ok(()),
            false => Err(format!(
                "Outside the bands of {}, so nothing is sent",
                match self.has_own_band_layout() {
                    true => raw(&layout.name),
                    false => layout.name.clone().into(),
                }
            )),
        }
    }

    /// The same for where the transceiver would send now. One that does not tell its frequency is not held back.
    pub fn transceiver_may_send(&self) -> Result<(), String> {
        let status = &self.transceiver.status;
        let value = |name: &str| status.values.get(name).copied();
        let split = value("split").is_some_and(|v| v != 0.0);
        let second = value("b").filter(|hz| split && *hz > 0.0);
        let Some(hz) = second.or(status.frequency) else {
            return Ok(());
        };
        let mode = status.mode.as_ref();
        let (low, high) = reach(mode.and_then(|m| m.like), mode.map_or("", |m| &m.name), hz);
        self.may_send(low, high)
    }

    // The strip above the spectrum

    /// The bands and their parts from `low` to `high`, for the strip above the spectrum.
    pub fn band_parts(&self, low: f64, high: f64) -> Vec<Part> {
        let layout = self.band_layout();
        let mut all = Vec::new();
        for band in &layout.bands {
            if band.to < low || band.from > high {
                continue;
            }
            all.push((band.from / 1e3, band.to / 1e3, band.title(), false));
            let parts = band
                .segments
                .iter()
                .filter(|s| s.to >= low && s.from <= high);
            all.extend(parts.map(|s| (s.from / 1e3, s.to / 1e3, s.usage.label().into(), true)));
        }
        all
    }

    // For the search and for other programs

    /// Name and deed of everything here that has no button in the ribbon.
    pub fn band_functions(&self) -> Vec<(String, std::rc::Rc<dyn Fn(&mut Self)>)> {
        type Run = std::rc::Rc<dyn Fn(&mut Station)>;
        let mut all: Vec<(String, Run)> = Vec::new();
        let connected = self.place_on_bands(true).is_some();
        for band in shown(self) {
            let title = band.title();
            let go = |radio: bool| -> Run {
                let name = band.name.clone();
                std::rc::Rc::new(move |s| {
                    let result = s.go_to_band(&name, radio);
                    s.or_say(result);
                })
            };
            all.push((format!("Go to the band {title}"), go(false)));
            if connected && !band.service {
                all.push((format!("Transceiver to the band {title}"), go(true)));
            }
        }
        let own = self.own_band_layouts();
        let names = own.iter().map(|l| (raw(&l.name), &l.name));
        let names = names.chain(shipped().iter().map(|l| (l.name.clone().into(), &l.name)));
        let itself = (SharedString::from(BY_ITSELF), &String::new());
        for (title, name) in std::iter::once(itself).chain(names) {
            let name = name.clone();
            let run: Run = std::rc::Rc::new(move |s| {
                let result = s.choose_band_layout(&name);
                s.or_say(result);
            });
            all.push((format!("{CHOSEN}: {title}"), run));
        }
        for (name, step) in [("Next band", 1), ("Band before", -1)] {
            let run: Run = std::rc::Rc::new(move |s| {
                let result = s.next_band(step, false);
                s.or_say(result);
            });
            all.push((name.into(), run));
        }
        all
    }

    /// The layout and where things are, for other programs.
    pub fn bands_state(&self) -> Value {
        let layout = self.band_layout();
        let own = self.own_band_layouts();
        let bands = layout.bands.iter().map(|b| {
            let places = |radio| {
                let (places, now) = self.band_places(b, radio);
                let all = places.iter().map(|p| json!({"frequency_hz": p.0, "mode": p.1}));
                json!({"places": all.collect::<Vec<_>>(), "now": now})
            };
            json!({
                "name": b.name, "from_hz": b.from, "to_hz": b.to, "mode": b.mode.label(), "first_hz": b.home,
                "on": b.on, "service": b.service, "parts": b.parts(), "receiver": places(false),
                "transceiver": places(true),
            })
        });
        let place = |radio| {
            self.band_words(radio)
                .map(|(words, outside)| json!({"where": plain(&words), "outside": outside}))
        };
        json!({
            "layout": layout.name, "by_itself": self.band_layout_is_by_itself(), "region": self.band_region(),
            "own": own.iter().map(|l| &l.name).collect::<Vec<_>>(),
            "shipped": shipped().iter().map(|l| &l.name).collect::<Vec<_>>(),
            "bands": bands.collect::<Vec<_>>(),
            "receiver": place(false), "transceiver": place(true),
            "transceiver_may_send": self.transceiver_may_send().err().map_or(json!(true), Value::from),
        })
    }
}

/// Without the marks around what somebody typed.
fn plain(words: &str) -> String {
    words.replace('\u{2060}', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions_by_locator_and_callsign() {
        let at = |grid: &str| region_at(Location::from_grid(grid).unwrap());
        for (grid, region) in [
            ("JO40", Some(1)),
            ("KN41", Some(1)),
            ("IO91", Some(1)),
            ("KG33", Some(1)),
            ("HP94", Some(1)),
            ("FN31", Some(2)),
            ("GF15", Some(2)),
            ("BL11", Some(2)),
            ("BP51", Some(2)),
            ("PM95", Some(3)),
            ("QF56", Some(3)),
            ("RF80", Some(3)),
            ("OI33", Some(3)),
            // China or Mongolia.
            ("ON80", None),
        ] {
            assert_eq!(at(grid), region, "{grid}");
        }
        let countries = perfect_sdr_entity::Countries::default();
        let of = |call: &str| region_of(&countries.find(call).unwrap());
        for (call, region) in [
            ("DL0ABC", 1),
            ("TA1ABC", 1),
            ("UA9ABC", 1),
            ("UN7ABC", 1),
            ("W1AW", 2),
            ("KH6ABC", 2),
            ("PY2ABC", 2),
            ("JA1ABC", 3),
            ("VK2ABC", 3),
            ("EP2ABC", 3),
        ] {
            assert_eq!(of(call), region, "{call}");
        }
    }

    #[test]
    fn signals_reach_beside_their_frequency() {
        use perfect_sdr_rig::Mode;
        let region = &shipped()[0];
        let fits = |mode, name: &str, hz| {
            let (low, high) = reach(Some(mode), name, hz);
            region.allows(low, high)
        };
        assert!(fits(Mode::Usb, "USB", 14.347e6) && !fits(Mode::Usb, "USB", 14.349e6));
        assert!(!fits(Mode::Lsb, "LSB", 7.001e6) && fits(Mode::Lsb, "LSB", 7.2e6));
        assert!(fits(Mode::Usb, "USB-D", 136e3) && fits(Mode::Usb, "USB", 474.2e3));
        assert!(fits(Mode::Cw, "CW", 7.001e6) && !fits(Mode::Cw, "CW", 7e6));
        assert!(fits(Mode::Fm, "FM", 145.99e6) && !fits(Mode::Fm, "FM", 145.998e6));
    }

    #[test]
    fn data_modes_are_known_by_their_names() {
        let modes = |all: &[&str]| all.iter().map(|m| m.to_string()).collect::<Vec<_>>();
        let found = |all: &[&str]| data_mode(&modes(all)).cloned();
        assert_eq!(found(&["LSB", "USB", "PKTUSB"]).as_deref(), Some("PKTUSB"));
        assert_eq!(found(&["USB-D", "DATA"]).as_deref(), Some("USB-D"));
        assert_eq!(found(&["USB", "CW"]), None);
        assert!(is_data("DATA-U") && is_data("RTTY") && !is_data("USB"));
    }

    #[test]
    fn places_come_back() {
        let spot = |hz: f64| (hz, "USB".to_string());
        let stack = Stack {
            now: 2,
            places: vec![spot(14e6), spot(14.1e6), spot(14.2e6)],
        };
        let all = BTreeMap::from([("20 m".to_string(), stack)]);
        let back = read_stacks(&write_stacks(&all));
        assert_eq!(back["20 m"].now, 2);
        assert_eq!(back["20 m"].places, all["20 m"].places);
        assert!(read_stacks("nonsense").is_empty());
        assert!(read_stacks(r#"{"20 m":{"now":1,"places":[[14e6,"USB"]]}}"#).is_empty());
    }
}
