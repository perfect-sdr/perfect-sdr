// SPDX-License-Identifier: MPL-2.0

//! Handheld radios on their programming cable: reading them, keeping what was in them, changing their channels and
//! giving them channels for satellites. The memory of the radio is the work of `perfect_sdr_handheld`.
//!
//! There are two copies of a memory: how the radio has it, and how it should be. Everything here changes only the second
//! one, until somebody presses Write. Whatever is in the radio is kept in a file before anything is written.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{Context, Div, Stateful};
use perfect_sdr_handheld::{
    Channel, Family, Image, Job, Power, Setting, Task, Tone, doppler, from_csv, is_serial, made_up,
    to_csv, usb_ports,
};
use serde_json::{Value, json};

use crate::files::{self, Folder};
use crate::orbit::{Outlook, Pass, Purpose, SATELLITES, Satellite, compass};
use crate::records::{Ask, FileWish};
use crate::ribbon::{Action::*, Entry};
use crate::station::*;

mod inventory;
mod models;
mod plan;

pub use inventory::{
    CODE, KIND, MODEL, NOTE, Owned, PLACE, Part, SERIAL, TYPED, picture, satellites_in,
};
use inventory::{file_label, has_label, someone_else};
pub use models::{ANOTHER, FIND, UV_5R, family_of, kinds, models_like};
pub use plan::{Line, Stage, VOICE, VOICES, countdown, purpose};

pub const ADDRESS: &str = "Handheld port";
/// What the person calls the radio, for the names of the backups.
pub const LABEL: &str = "Name of this handheld";
pub const SATELLITE: &str = "Satellite in the handheld";
pub const WIDTH: &str = "Doppler step";
pub const FIRST: &str = "First satellite channel";
const FIRST_USUAL: &str = "100";
pub const WIDTHS: &[&str] = &["5 kHz", "2.5 kHz"];

/// The form for a channel.
pub const CALLED: &str = "Channel name";
pub const RECEIVE: &str = "Channel receives, MHz";
pub const SEND: &str = "Channel sends, MHz";
pub const SEND_TONE: &str = "Channel sends tone";
pub const RECEIVE_TONE: &str = "Channel waits for tone";
pub const FORM: [&str; 5] = [CALLED, RECEIVE, SEND, SEND_TONE, RECEIVE_TONE];
pub const POWER: &str = "Channel power";
pub const BROAD: &str = "Channel bandwidth";
pub const SCANNED: &str = "Channel in the scan of the radio";
pub const POWERS: &[&str] = &["High", "Medium", "Low"];
pub const BROADS: &[&str] = &["Wide", "Narrow"];
pub const SCANS: &[&str] = &["Scanned", "Left out"];
/// They belong to the form and are not kept.
pub const CHOSEN: [&str; 4] = [POWER, BROAD, SCANNED, KIND];

pub const TEXTS: [(&str, &str); 14] = [
    (ADDRESS, ""),
    (LABEL, ""),
    (CODE, ""),
    (FIND, ""),
    (MODEL, ""),
    (SERIAL, ""),
    (PLACE, ""),
    (NOTE, ""),
    (FIRST, FIRST_USUAL),
    (CALLED, ""),
    (RECEIVE, ""),
    (SEND, ""),
    (SEND_TONE, ""),
    (RECEIVE_TONE, ""),
];
pub const OPTIONS: [(&str, &str); 7] = [
    (KIND, UV_5R),
    (SATELLITE, "ISS"),
    (WIDTH, "5 kHz"),
    (VOICE, VOICES[0]),
    (POWER, "High"),
    (BROAD, "Wide"),
    (SCANNED, "Scanned"),
];

/// The texts of the info buttons.
pub const HELP: &[(&str, &str)] = &[
    (
        "Handhelds tab",
        "Your handheld radios: what each one is called and where it is, what is in it and its backups. Many of them are read and written over their cable, such as the Baofeng UV-5R, UV-82 and UV-17 Pro and the Quansheng UV-K5.",
    ),
    (
        "Add a handheld",
        "Puts another radio into the list, with the next free number. Radios whose memory cannot be read here yet can be in the list too.",
    ),
    (
        CODE,
        "A short number or word for this radio, such as 001. Write the same on a sticker on the radio, then you always know which one it is. The backups are named after it.",
    ),
    (
        KIND,
        "Those that say With cable can be read and written over the cable. For all others the list keeps what you write about them.",
    ),
    (
        MODEL,
        "The exact name of the radio, if you like, such as UV-5R Plus.",
    ),
    (SERIAL, "It stands on the sticker below the battery."),
    (PLACE, "Where the radio is, or who has it."),
    (NOTE, "Anything else you want to remember about this radio."),
    (
        ADDRESS,
        "The serial port with the programming cable, such as COM3 or /dev/ttyUSB0. Empty is the cable that is plugged in. A box in the network that has a serial port works too, with its port, such as 192.168.1.30:4001. Such a box must be set to the speed of the radio: 9600 baud, for a UV-K5 38400, for a UV-17 Pro and newer ones 115200.",
    ),
    (
        LABEL,
        "What you call this radio, such as Red one or Car. It stands in the list and on its backups.",
    ),
    (
        "Read the handheld",
        "Fetches everything that is in the radio, which takes about half a minute. A backup of it is saved at the same time. Switch the radio on first and push the plug in all the way.",
    ),
    (
        "Write to the handheld",
        "Puts your changes into the radio. First everything that is in it is saved as a backup, then only what is different is written and checked. The radio must stay on and connected until then.",
    ),
    (
        "Undo the changes",
        "Forgets the changes that are not in the radio yet.",
    ),
    ("Stop the handheld", "Stops reading or writing."),
    (
        "Channels of the handheld",
        "What is in the memory of the radio, with your changes. Click a channel to change it. Those with a mark are not in the radio yet.",
    ),
    (
        "New channel",
        "Fills in the form for the first empty channel.",
    ),
    (
        CALLED,
        "Letters, digits and signs. A UV-5R shows 7 of them, a UV-K5 10, a UV-17 Pro 12 and a UV-B5 5.",
    ),
    (
        RECEIVE,
        "Where the radio listens in this channel, such as 145.500.",
    ),
    (
        SEND,
        "Where it sends, such as 145.000. The same frequency as above without a repeater. Empty is a channel that only receives, which not every radio has.",
    ),
    (
        SEND_TONE,
        "What a repeater wants to hear: a CTCSS tone such as 67.0 or a DCS code such as D023N. Empty is none.",
    ),
    (
        RECEIVE_TONE,
        "The radio stays silent until it hears this tone. Empty lets you hear everybody.",
    ),
    (POWER, "How strong the radio sends in this channel."),
    (
        BROAD,
        "Wide is 25 kHz and usual for amateurs and satellites, narrow is 12.5 kHz.",
    ),
    (
        SCANNED,
        "Whether the radio listens to this channel when it searches its memory.",
    ),
    (
        SATELLITE,
        "Satellites that a handheld radio can hear: they send in FM on 2 m or 70 cm.",
    ),
    (
        WIDTH,
        "How far the channels of a satellite are from each other. 5 kHz is enough for FM, 2.5 kHz needs more channels and is more exact.",
    ),
    (
        FIRST,
        "The channels of satellites begin here, or at the next place with enough empty channels.",
    ),
    (FIND, "Type a maker or a model, such as FT-60 or Quansheng."),
    (
        VOICE,
        "Says the channel aloud when it is time for the next one, so that you can look at the sky and not at the screen.",
    ),
    (
        "Guide through the pass",
        "For outside, on a tablet or a phone: shows in large letters which channel to choose now, how long it fits, and where the satellite is. It needs no internet. Start it before the satellite rises.",
    ),
    (
        "Print the channels of the pass",
        "Puts this pass on paper: the times, the channel for each of them, the frequencies and the direction. Where nothing can be printed it is saved as a PDF.",
    ),
    (
        "Delete the handheld",
        "Takes this radio out of the list, after a question. Its backups stay.",
    ),
    (
        "Put the satellite into the handheld",
        "Makes a row of channels for the satellite. It is heard too high while it comes closer and too low when it goes away; each channel fits a part of the pass, for listening and for sending. They fit every pass, so once is enough.",
    ),
    (
        "Followed satellite into the handheld",
        "Does that for the satellite that the Satellites screen shows.",
    ),
    (
        "Channel in the pass",
        "Which channel fits when in the next pass. Turn the radio on to the next channel when its time has come.",
    ),
    (
        "Settings of the handheld",
        "What can also be set in the menu of the radio. The changes go into it with Write.",
    ),
    (
        "Backups of the handheld",
        "What was in this radio, saved every time it was read and before anything was written. Put back makes the radio on the cable as it was then.",
    ),
    (
        "Import channels",
        "Takes channels from a CSV list, or a whole memory from an IMG file, as CHIRP and others save them. A memory comes to the backups.",
    ),
    (
        "Export channels",
        "Saves the channels as a CSV list that CHIRP and spreadsheets can open.",
    ),
];

/// Access tones of satellites in tenths of a hertz, by their number in the catalog. The second one switches the
/// repeater on for some minutes. Source: the frequency lists of AMSAT and the operators.
const TONES: [(u64, u16, Option<u16>); 6] = [
    (25544, 670, None),
    (27607, 670, Some(744)),
    (43017, 670, None),
    (61781, 670, None),
    (40931, 885, None),
    (43678, 1413, None),
];
/// Two signals nearer than this are heard in the same channel, in MHz.
const NEAR: f64 = 0.001;
/// A row is calculated for the next pass again after so many ticks.
const LOOK: u64 = 40;

/// The color of the channel that fits now.
pub const FITS: u32 = 0x4caf62;

/// A signal of a satellite that a handheld radio can use.
struct Signal {
    /// The letter in the names of its channels.
    kind: char,
    down: f64,
    up: Option<f64>,
}

/// What of a satellite fits a handheld radio.
fn signals(satellite: &Satellite, family: Family) -> Vec<Signal> {
    let fits = |mhz: f64| family.possible((mhz * 1e6).round() as u32).is_ok();
    let mut found: Vec<Signal> = Vec::new();
    for channel in satellite.channels {
        let kind = match channel.purpose() {
            Purpose::Repeater => 'R',
            Purpose::Picture => 'P',
            Purpose::Voice => 'V',
            _ => continue,
        };
        let heard = found
            .iter()
            .any(|s| (s.down / 1e6 - channel.down).abs() < NEAR);
        if !matches!(channel.mode, "NFM" | "FM" | "SSTV") || !fits(channel.down) || heard {
            continue;
        }
        let up = channel.up.parse::<f64>().ok().filter(|up| fits(*up));
        // Nobody must call on the frequency of a satellite by mistake.
        if up.is_none() && !family.can_only_listen() {
            continue;
        }
        found.push(Signal {
            kind,
            down: channel.down * 1e6,
            up: up.map(|up| up * 1e6),
        });
    }
    // Where one talks comes first.
    found.sort_by_key(|s| s.kind != 'R');
    found
}

/// The names of the satellites that a handheld radio can hear.
pub fn satellites() -> Vec<&'static str> {
    let useful = |s: &&Satellite| !signals(s, Family::Uv5r).is_empty();
    SATELLITES.iter().filter(useful).map(|s| s.name).collect()
}

/// Up to four letters of the name of a satellite.
fn short(name: &str) -> String {
    let letters = name.chars().filter(char::is_ascii_alphanumeric);
    letters.take(4).collect::<String>().to_uppercase()
}

/// Whether a channel was made for this satellite.
fn is_of(name: &str, short: &str) -> bool {
    name.strip_prefix(short).is_some_and(|rest| {
        let mut rest = rest.chars();
        match rest.next() {
            Some('A') => rest.as_str() == "RM",
            Some(' ') => {
                rest.next().is_some_and(|k| "RPV".contains(k))
                    && rest.next().is_some_and(|n| n.is_ascii_digit())
            }
            _ => false,
        }
    })
}

/// The channels of a satellite in the memory of a radio.
fn channels_of(satellite: &Satellite, image: &Image) -> Vec<(usize, Channel)> {
    let short = short(satellite.name);
    let family = image.family();
    if family.letters() >= LONG_NAME {
        return image
            .channels()
            .filter(|(_, c)| is_of(&c.name, &short))
            .collect();
    }
    // Without room for such a name only the frequencies tell it. The name is for the screen.
    let widths = [5000.0, 2500.0];
    let made = widths.map(|w| channels_for(satellite, w, family)).concat();
    let same = |(number, c): (usize, Channel)| {
        let made = made.iter().find(|m| {
            (m.receive, m.send, m.send_tone) == (c.receive, c.send, c.send_tone) && m.wide == c.wide
        })?;
        let name = made.name.clone();
        Some((number, Channel { name, ..c }))
    };
    image.channels().filter_map(same).collect()
}

/// How a channel of a satellite is called in a radio with little room: `ISSR1`.
fn name_for(name: &str, family: Family) -> String {
    if family.letters() >= LONG_NAME {
        return name.into();
    }
    let rest = name.get(4..).unwrap_or("").trim_start();
    let begin = name.get(..3).unwrap_or(name);
    family.usual(&format!("{begin}{rest}"))
}

/// Letters that the names of the channels of a satellite need.
const LONG_NAME: usize = 7;

/// The channels for a satellite, for every pass.
fn channels_for(satellite: &Satellite, width: f64, family: Family) -> Vec<Channel> {
    let short = short(satellite.name);
    let tones = TONES.iter().find(|t| t.0 == satellite.number);
    let mut all = Vec::new();
    for signal in signals(satellite, family) {
        let steps = doppler::row(signal.down, signal.up, width, &[]);
        let tone = |send: Option<u32>| match (send, tones) {
            (Some(_), Some(t)) => Tone::Ctcss(t.1),
            _ => Tone::None,
        };
        let row = steps.iter().enumerate().map(|(i, step)| Channel {
            name: format!("{short} {}{}", signal.kind, i + 1),
            receive: step.receive,
            send: step.send,
            send_tone: tone(step.send),
            wide: true,
            ..Default::default()
        });
        let row: Vec<Channel> = row.collect();
        if let Some(arm) = tones.and_then(|t| t.2)
            && signal.up.is_some()
        {
            all.push(Channel {
                name: format!("{short}ARM"),
                send_tone: Tone::Ctcss(arm),
                ..row[row.len() / 2].clone()
            });
        }
        all.extend(row);
    }
    all
}

/// One channel in the next pass.
#[derive(Clone, PartialEq, Debug)]
pub struct Turn {
    pub channel: usize,
    /// Whether it is in the memory, or only would be there.
    pub there: bool,
    pub name: String,
    pub receive: u32,
    pub send: Option<u32>,
    pub from: f64,
    pub until: f64,
}

/// A pass with the channels that fit.
#[derive(Clone)]
pub struct Timetable {
    pub pass: Pass,
    /// The channels and the step it was made with.
    made: plan::Made,
    pub rise: f64,
    pub set: f64,
    pub highest: f64,
    /// Each signal has its own row.
    pub rows: Vec<Vec<Turn>>,
}

#[derive(Default)]
pub struct Handheld {
    /// How the radio has it, and how it should be.
    base: Option<Image>,
    wanted: Option<Image>,
    job: Option<(Job, &'static str)>,
    /// The radios in the list, the chosen one, and which part of it is shown.
    owned: Vec<Owned>,
    pub radio: Option<String>,
    pub part: Part,
    /// Changes of the others that are not written yet: how the radio has it, and how it should be.
    waiting: HashMap<String, (Image, Image)>,
    shown: inventory::Shown,
    /// A backup is shown in place of the memory.
    is_visiting: bool,
    /// The radio that takes the memory on the cable although it looks like that of another one.
    sure: Option<String>,
    /// What went wrong last.
    pub problem: Option<String>,
    /// The channel in the form.
    pub chosen: Option<usize>,
    /// The cables that are plugged in.
    ports: Vec<String>,
    backups: Option<Vec<PathBuf>>,
    pub timetable: Option<Timetable>,
    pub plan: plan::Plan,
    /// The kept memory was looked for.
    asked: bool,
    /// A radio that does not exist, among the sample signals.
    sample: Option<made_up::MadeUp>,
}

impl Handheld {
    /// What the memory is that is shown.
    fn family(&self) -> Family {
        self.wanted
            .as_ref()
            .map_or(Family::default(), Image::family)
    }

    pub fn wanted(&self) -> Option<&Image> {
        self.wanted.as_ref()
    }

    /// The channels that are different in the radio.
    pub fn changes(&self) -> Vec<usize> {
        match (&self.base, &self.wanted) {
            (Some(base), Some(wanted)) => wanted.changes(base),
            _ => Vec::new(),
        }
    }

    pub fn is_changed(&self) -> bool {
        self.base != self.wanted
    }

    pub fn is_busy(&self) -> bool {
        self.job.is_some()
    }

    /// What it is doing and how much of that is done.
    pub fn progress(&self) -> Option<(&'static str, f32)> {
        let (job, _) = self.job.as_ref()?;
        let progress = job.progress();
        Some((progress.doing, progress.done))
    }
}

/// Where the backups are.
fn backup_folder() -> Result<PathBuf, String> {
    Ok(files::folder(Folder::Documents)?.join("Handheld radios"))
}

/// Where the first version had the memory of the only radio it knew.
pub fn kept() -> Option<PathBuf> {
    Some(crate::config::folder()?.join("handheld.img"))
}

fn save(path: &Path, file: &[u8]) -> Result<(), String> {
    let wrong = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(wrong)?;
    }
    std::fs::write(path, file).map_err(wrong)
}

/// Every backup, the newest first.
fn all_backups() -> Vec<PathBuf> {
    backup_folder().map_or(Vec::new(), |f| backups_in(&f))
}

fn backups_in(folder: &Path) -> Vec<PathBuf> {
    let Ok(files) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let is_backup = |p: &PathBuf| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("img"));
    let mut all: Vec<PathBuf> = files
        .flatten()
        .map(|f| f.path())
        .filter(is_backup)
        .collect();
    all.sort();
    all.reverse();
    all
}

/// Saves a memory under the time and the name of the radio, if the newest backup is not the same.
fn back_up(image: &Image, label: &str, folder: &Path) -> Result<(), String> {
    let file = image.to_file();
    let label = file_label(label);
    let same = |p: &PathBuf| std::fs::read(p).is_ok_and(|old| old == file);
    let newest = backups_in(folder)
        .into_iter()
        .find(|p| has_label(p, &label));
    if newest.is_some_and(|p| same(&p)) {
        return Ok(());
    }
    let time = now();
    let name = format!(
        "{}_{}Z {label}",
        date_at(time).replace('-', ""),
        clock_at(time).replace(':', "")
    );
    // Two in one second must not replace each other.
    let free = (1..100)
        .map(|n| match n {
            1 => folder.join(format!("{name}.img")),
            n => folder.join(format!("{name} {n}.img")),
        })
        .find(|p| !p.exists());
    save(&free.ok_or("There are too many backups")?, &file)
}

/// When a backup was made, and what its radio is called.
pub fn backup_words(path: &Path) -> (String, String) {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let time = stem.split_once("Z ").and_then(|(time, label)| {
        let digits = time.replace('_', "");
        let whole = digits.len() == 14 && digits.chars().all(|c| c.is_ascii_digit());
        whole.then(|| {
            let part = |a: usize, b: usize| &digits[a..b];
            let day = format!("{}-{}-{}", part(0, 4), part(4, 6), part(6, 8));
            (
                format!("{day} {}:{} UTC", part(8, 10), part(10, 12)),
                label.to_string(),
            )
        })
    });
    time.unwrap_or_else(|| (String::new(), stem.into_owned()))
}

pub fn mhz(hz: u32) -> String {
    let text = format!("{:.4}", f64::from(hz) / 1e6);
    text.strip_suffix('0').unwrap_or(&text).to_string()
}

fn hz(family: Family, name: &str, text: &str) -> Result<u32, String> {
    let number = text.trim().replace(',', ".").parse::<f64>().ok();
    let number = number.map(|n| (n * 1e6).round() as u32);
    number
        .filter(|hz| family.possible(*hz).is_ok())
        .ok_or_else(|| format!("{name}: the radio needs {}", family.bands()))
}

/// Which channel fits now, of a row.
pub fn turn_at(row: &[Turn], time: f64) -> Option<&Turn> {
    row.iter().find(|t| (t.from..t.until).contains(&time))
}

impl Station {
    /// The port to use: what is typed, or the cable that is plugged in.
    pub fn handheld_address(&mut self) -> Result<String, String> {
        let typed = self.text(ADDRESS).trim().to_string();
        if !typed.is_empty() {
            return Ok(typed);
        }
        if self.samples {
            let chosen = self.chosen_handheld().and_then(Owned::family);
            let family = chosen.unwrap_or_default();
            let sample = &mut self.handheld.sample;
            sample.take_if(|s| s.image().family() != family);
            let start = || made_up::MadeUp::start(made_up::image_of(family));
            return Ok(sample.get_or_insert_with(start).address());
        }
        self.look_for_cables();
        match self.handheld.ports.as_slice() {
            [port] => Ok(port.clone()),
            [] if crate::MOBILE => Err(
                "Apps cannot use a cable here. Type the address of a box that puts a serial port into the network"
                    .into(),
            ),
            [] => Err("There is no cable. Plug it in, or type its port".into()),
            ports => Err(format!("There are several ports: {}. Type one of them", ports.join(", "))),
        }
    }

    fn look_for_cables(&mut self) {
        // Tests must not find the cables of the person who runs them.
        self.handheld.ports = if cfg!(test) { Vec::new() } else { usb_ports() };
    }

    /// Collects what the radio said. Runs all the time.
    pub fn follow_handheld(&mut self) {
        if let Some(done) = self
            .handheld
            .job
            .as_ref()
            .and_then(|(job, _)| job.finished())
        {
            let (_, what) = self.handheld.job.take().expect("it was there");
            self.handheld.backups = None;
            // The person saw whose memory it is and read once more.
            let sure = self.handheld.sure.take().is_some();
            let other = match &done {
                Ok(done) if what == "Read" && !sure => self.other_with(&done.image),
                _ => None,
            };
            match done {
                Ok(_) if let Some(other) = other => {
                    self.handheld.sure = self.handheld.radio.clone();
                    let problem = format!(
                        "The radio on the cable has the channels of {other}. Choose that one, or read again to keep them here"
                    );
                    self.say(problem.clone());
                    self.handheld.problem = Some(problem);
                }
                Ok(done) => {
                    let count = done.image.channels().count();
                    self.handheld.is_visiting = false;
                    self.handheld.base = Some(done.image.clone());
                    self.handheld.wanted = Some(done.image.clone());
                    if let Some(id) = self.handheld.radio.clone() {
                        let result = self.keep_handheld_memory(&id, &done.image);
                        self.or_say(result);
                    }
                    self.handheld.problem = None;
                    self.handheld.timetable = None;
                    self.leave_channel();
                    self.say(match what {
                        "Read" => format!("The handheld is read, {count} channels"),
                        _ if done.written == 0 => "The handheld had all of this already".into(),
                        _ if !done.image.family().confirms() => {
                            "Everything was sent. The display of the radio shows whether it arrived"
                                .into()
                        }
                        _ => "The handheld is written and checked".into(),
                    });
                }
                Err(e) => {
                    log::warn!(target: "handheld", "{e}");
                    self.say(e.clone());
                    self.handheld.problem = Some(e);
                }
            }
        }
        self.follow_handheld_details();
        self.follow_guide();
        if self.screen != Screen::Handhelds {
            return;
        }
        self.take_over_handhelds();
        if self.handheld.backups.is_none() {
            self.handheld.backups = Some(all_backups());
        }
        if self.ticks.is_multiple_of(LOOK) {
            if self.handheld.job.is_none() {
                self.look_for_cables();
            }
            self.plan_handheld(now());
        }
    }

    /// The radio whose memory this is, if it is not the chosen one.
    fn other_with(&self, image: &Image) -> Option<String> {
        let chosen = self.chosen_handheld()?;
        let others = self.handheld.owned.iter().filter(|o| o.id != chosen.id);
        let others: Vec<(&Image, String)> = others
            .filter_map(|o| Some((o.memory.as_ref()?, o.words())))
            .collect();
        let others = others.iter().map(|(image, words)| (*image, words.as_str()));
        someone_else(image, chosen.memory.as_ref(), others).map(String::from)
    }

    /// Whether a backup is shown in place of what the radio has.
    pub fn shows_backup(&self) -> bool {
        self.handheld.is_visiting
    }

    pub fn handheld_backups(&self) -> &[PathBuf] {
        self.handheld.backups.as_deref().unwrap_or_default()
    }

    /// What is known about the connection, in a few words.
    pub fn handheld_words(&self) -> String {
        if let Some((doing, _)) = self.handheld.progress() {
            return doing.into();
        }
        if let Some(problem) = &self.handheld.problem {
            return problem.clone();
        }
        let typed = self.text(ADDRESS).trim();
        match self.handheld.ports.as_slice() {
            _ if !typed.is_empty() && is_serial(typed) => format!("Uses {typed}"),
            _ if !typed.is_empty() => "Uses a port in the network".into(),
            _ if self.samples => "A made-up handheld to try it".into(),
            [port] => format!("Cable on {port}"),
            [] if crate::MOBILE => "Needs a serial port in the network".into(),
            [] => "No cable plugged in".into(),
            ports => format!("{} ports, type the one of the cable", ports.len()),
        }
    }

    /// What to do on the radio before it is read or written, for those that only send when a key is pressed.
    pub fn handheld_hint(&self) -> Option<&'static str> {
        let family = self.chosen_handheld()?.family()?;
        family
            .by_hand()
            .filter(|_| !self.handheld.is_busy())
            .map(|hand| hand.prepare)
    }

    fn start_handheld(&mut self, what: &'static str, task: Task) -> Result<(), String> {
        if self.handheld.is_busy() {
            return Err("The handheld is busy".into());
        }
        if self.chosen_handheld().is_some_and(|o| !o.is_known()) {
            return Err("The memory of this kind of radio cannot be read here yet".into());
        }
        let address = self.handheld_address()?;
        if self.handheld.owned.is_empty() {
            self.add_handheld()?;
        }
        self.save_handheld_details()?;
        let chosen = self.chosen_handheld().ok_or("Choose a radio first")?;
        let label = chosen.label();
        let family = chosen
            .family()
            .ok_or("The memory of this kind of radio cannot be read here yet")?;
        let own = chosen.memory.clone();
        let others = self.handheld.owned.iter().filter(|o| o.id != chosen.id);
        let others: Vec<(Image, String)> = others
            .filter_map(|o| Some((o.memory.clone()?, o.label())))
            .collect();
        let folder = backup_folder()?;
        let keep = Box::new(move |image: &Image| {
            let others = others.iter().map(|(image, label)| (image, label.as_str()));
            let label = someone_else(image, own.as_ref(), others).unwrap_or(&label);
            back_up(image, label, &folder)
        });
        self.handheld.problem = None;
        self.handheld.job = Some((Job::start(address, family, task, keep), what));
        Ok(())
    }

    pub fn read_handheld(&mut self) -> Result<(), String> {
        if self.handheld.is_changed() {
            return Err(
                "There are changes that are not in the handheld yet. Write or undo them first"
                    .into(),
            );
        }
        let sure = self.handheld.sure.clone();
        self.start_handheld("Read", Task::Read)?;
        self.handheld.sure = sure.filter(|s| self.handheld.radio.as_ref() == Some(s));
        Ok(())
    }

    /// Puts the changes into the radio.
    pub fn write_handheld(&mut self) -> Result<(), String> {
        let (Some(before), Some(after)) = (&self.handheld.base, &self.handheld.wanted) else {
            return Err("Read the handheld first".into());
        };
        if before == after {
            return Err("There is nothing to write, the handheld has everything".into());
        }
        let task = Task::Write {
            before: before.clone(),
            after: after.clone(),
        };
        self.start_handheld("Write", task)
    }

    pub fn stop_handheld(&mut self) {
        if let Some((job, _)) = &self.handheld.job {
            job.stop();
        }
    }

    pub fn undo_handheld(&mut self) {
        self.handheld.wanted = self.handheld.base.clone();
        self.handheld.timetable = None;
        self.leave_channel();
    }

    /// Makes the radio as it was in a backup.
    pub fn restore_handheld(&mut self, path: &Path) -> Result<String, String> {
        let file = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        self.start_handheld("Restore", Task::Restore(Image::from_file(&file)?))?;
        Ok("The backup goes into the handheld".into())
    }

    /// Shows a backup instead of what was read. The radio is only written if it has the same.
    pub fn open_handheld_backup(&mut self, path: &Path) -> Result<(), String> {
        if self.handheld.is_busy() {
            return Err("The handheld is busy".into());
        }
        if self.handheld.is_changed() {
            return Err(
                "There are changes that are not in the handheld yet. Write or undo them first"
                    .into(),
            );
        }
        let file = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let image = Image::from_file(&file)?;
        self.handheld.base = Some(image);
        self.undo_handheld();
        self.handheld.is_visiting = true;
        self.handheld.part = Part::Channels;
        Ok(())
    }

    /// The memory with the changes, if it may be changed now.
    fn handheld_image(&mut self) -> Result<&mut Image, String> {
        if self.handheld.is_busy() {
            return Err("The handheld is busy".into());
        }
        self.handheld.timetable = None;
        let image = self.handheld.wanted.as_mut();
        image.ok_or("Read the handheld first".into())
    }

    // The channels

    fn leave_channel(&mut self) {
        self.handheld.chosen = None;
        self.editing = self.editing.filter(|f| !FORM.contains(f));
    }

    /// Opens a channel in the form.
    pub fn choose_channel(&mut self, number: usize) {
        self.handheld.part = Part::Channels;
        match self.handheld.wanted.is_some() {
            true => {
                self.fill_channel(number);
                self.open_channel_page();
            }
            false => self.say("Read the handheld first"),
        }
    }

    pub fn fill_channel(&mut self, number: usize) {
        let Some(image) = &self.handheld.wanted else {
            return;
        };
        let channel = image.channel(number).unwrap_or(Channel {
            wide: true,
            scan: true,
            ..Default::default()
        });
        let shown = |hz: u32| if hz == 0 { String::new() } else { mhz(hz) };
        for (name, text) in [
            (CALLED, channel.name.clone()),
            (RECEIVE, shown(channel.receive)),
            (SEND, channel.send.map_or(String::new(), shown)),
            (SEND_TONE, channel.send_tone.to_string()),
            (RECEIVE_TONE, channel.receive_tone.to_string()),
        ] {
            self.texts.insert(name, text);
        }
        self.options.insert(POWER, power_word(channel.power));
        self.options
            .insert(BROAD, BROADS[usize::from(!channel.wide)]);
        self.options
            .insert(SCANNED, SCANS[usize::from(!channel.scan)]);
        self.handheld.chosen = Some(number);
    }

    pub fn new_channel(&mut self) {
        match self
            .handheld
            .wanted
            .as_ref()
            .map(|i| i.free(i.family().numbers().start, 1))
        {
            Some(Some(free)) => {
                self.choose_channel(free);
                self.wants_keyboard = true;
                self.editing = Some(RECEIVE);
            }
            Some(None) => self.say("All channels of the handheld are used"),
            None => self.say("Read the handheld first"),
        }
    }

    /// Takes what the form says.
    pub fn save_channel(&mut self) -> Result<(), String> {
        let number = self.handheld.chosen.ok_or("Choose a channel first")?;
        let text = |name: &str| self.text(name).trim().to_string();
        let family = self.handheld.family();
        let channel = Channel {
            name: family.usual(&text(CALLED)),
            receive: hz(family, RECEIVE, &text(RECEIVE))?,
            send: match text(SEND).as_str() {
                "" => None,
                typed => Some(hz(family, SEND, typed)?),
            },
            send_tone: text(SEND_TONE).parse()?,
            receive_tone: text(RECEIVE_TONE).parse()?,
            power: match self.option(POWER) {
                "High" => Power::High,
                "Medium" => Power::Middle,
                _ => Power::Low,
            },
            wide: self.option(BROAD) == BROADS[0],
            scan: self.option(SCANNED) == SCANS[0],
        };
        self.handheld_image()?.set_channel(number, Some(&channel))?;
        self.fill_channel(number);
        Ok(())
    }

    pub fn save_typed_channel(&mut self) {
        match self.save_channel() {
            Ok(()) => self.say("The channel is changed here. Write puts it into the handheld"),
            Err(e) => self.say(e),
        }
    }

    pub fn delete_channel(&mut self, number: usize) -> Result<(), String> {
        self.handheld_image()?.set_channel(number, None)?;
        self.leave_channel();
        Ok(())
    }

    pub fn delete_chosen_channel(&mut self) {
        let result = match self.handheld.chosen {
            Some(number) => self.delete_channel(number),
            None => Err("Choose a channel first".into()),
        };
        self.or_say(result);
    }

    /// Sets a setting of the radio to the next or the previous value.
    pub fn step_handheld_setting(&mut self, setting: &'static Setting, back: bool) {
        let result = self.handheld_image().and_then(|image| {
            let values = setting.values;
            let now = image.setting(setting);
            let place = now.and_then(|v| values.iter().position(|o| *o == v));
            let step = if back { values.len() - 1 } else { 1 };
            let next = place.map_or(0, |p| (p + step) % values.len());
            image.set_setting(setting, values[next])
        });
        self.or_say(result);
    }

    pub fn set_handheld_setting(&mut self, setting: &Setting, value: &str) -> Result<(), String> {
        self.handheld_image()?.set_setting(setting, value)
    }

    // Satellites

    fn handheld_width(&self) -> f64 {
        match self.option(WIDTH) {
            "2.5 kHz" => 2500.0,
            _ => 5000.0,
        }
    }

    fn first_channel(&self) -> Result<usize, String> {
        let typed = self.text(FIRST).trim();
        let numbers = self.handheld.family().numbers();
        match typed.parse() {
            Ok(number) if numbers.contains(&number) => Ok(number),
            // What stands there at first is too much for the small ones.
            _ if typed == FIRST_USUAL => Ok(numbers.start),
            _ => Err(format!(
                "{FIRST}: a number from {} to {}",
                numbers.start,
                numbers.end - 1
            )),
        }
    }

    /// Puts the channels for a satellite into the memory, in place of those it had there.
    pub fn add_satellite_channels(&mut self) -> Result<String, String> {
        let name = self.option(SATELLITE);
        let satellite = SATELLITES.iter().find(|s| s.name == name);
        let satellite = satellite.ok_or("Choose a satellite first")?;
        let family = self.handheld.family();
        let channels = channels_for(satellite, self.handheld_width(), family);
        if channels.is_empty() {
            return Err(format!("{name} sends nothing that this radio can use"));
        }
        let first = self.first_channel()?;
        let image = self.handheld_image()?;
        let mut new = image.clone();
        let old = channels_of(satellite, image).into_iter();
        let old: Vec<usize> = old.map(|(n, _)| n).collect();
        for number in &old {
            new.set_channel(*number, None)?;
        }
        // Where they were before, if there is still enough room.
        let start = old
            .first()
            .copied()
            .filter(|s| new.free(*s, channels.len()) == Some(*s));
        let start = start
            .or_else(|| new.free(first, channels.len()))
            .or_else(|| new.free(0, channels.len()))
            .ok_or(format!(
                "{name} needs {} empty channels in a row",
                channels.len()
            ))?;
        for (i, channel) in channels.iter().enumerate() {
            let channel = Channel {
                name: name_for(&channel.name, family),
                ..channel.clone()
            };
            new.set_channel(start + i, Some(&channel))?;
        }
        *image = new;
        self.leave_channel();
        self.plan_handheld(now());
        Ok(format!(
            "{name} is in the channels {start} to {}. Write puts them into the handheld",
            start + channels.len() - 1
        ))
    }

    /// Opens this page with a satellite, for the button on its own page.
    pub fn pass_to_handheld(&mut self, satellite: usize) {
        let name = SATELLITES[satellite].name;
        if !satellites().contains(&name) {
            return self.say(format!("{name} sends nothing that a handheld can hear"));
        }
        self.show(Screen::Handhelds);
        self.handheld.part = Part::Satellites;
        self.set_option(SATELLITE, name);
        // It may have been kept from the last time.
        self.follow_handheld();
        self.plan_handheld(now());
        self.open_handheld_page();
        if self.handheld.wanted.is_some() {
            let done = self.add_satellite_channels();
            self.tell(done);
        }
    }

    // Files

    /// A list with channels, or the memory of a radio.
    pub fn import_handheld(&mut self, path: &Path) -> Result<String, String> {
        let wrong = |e: std::io::Error| format!("{}: {e}", path.display());
        // The largest list has some kilobytes.
        if std::fs::metadata(path).map_err(wrong)?.len() > 1 << 20 {
            return Err("This file is too large for channels of a handheld".into());
        }
        let file = std::fs::read(path).map_err(wrong)?;
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("img"))
        {
            let image = Image::from_file(&file)?;
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            let label = match self.chosen_handheld() {
                Some(chosen) => format!("{} {stem}", chosen.code()),
                None => stem.into(),
            };
            back_up(&image, &label, &backup_folder()?)?;
            self.handheld.backups = Some(all_backups());
            return Ok("The memory is with the backups now".into());
        }
        self.import_channels(&String::from_utf8_lossy(&file))
    }

    /// Takes the channels of a list into the places it names.
    pub fn import_channels(&mut self, text: &str) -> Result<String, String> {
        let (channels, problems) = from_csv(text, self.handheld.family())?;
        let image = self.handheld_image()?;
        let mut new = image.clone();
        let mut problems = problems;
        let mut count = 0;
        for (number, channel) in &channels {
            match new.set_channel(*number, Some(channel)) {
                Ok(()) => count += 1,
                Err(e) => problems.push(e),
            }
        }
        *image = new;
        self.leave_channel();
        let done = format!("{count} channels taken over");
        Ok(match problems.first() {
            None => done,
            Some(first) => format!("{done}, {} left out: {first}", problems.len()),
        })
    }

    /// The channels as a list.
    pub fn handheld_csv(&self) -> Result<String, String> {
        let image = self.handheld.wanted.as_ref();
        Ok(to_csv(image.ok_or("Read the handheld first")?.channels()))
    }

    pub fn handheld_export_name(&self) -> String {
        format!("Handheld {}.csv", date())
    }

    pub fn export_handheld(&self, path: &Path) -> Result<String, String> {
        save(path, self.handheld_csv()?.as_bytes())?;
        Ok(format!("The channels are saved: {}", path.display()))
    }

    /// Exports to a place that nobody was asked about.
    pub fn export_handheld_beside(&self) -> Result<String, String> {
        self.export_handheld(&backup_folder()?.join(self.handheld_export_name()))
    }

    pub fn ask_restore_handheld(&mut self, path: PathBuf) {
        self.ask(Ask::RestoreHandheld(path));
    }

    // For the pages

    /// The functions of this screen, for Ctrl+K.
    pub fn handheld_ribbon(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let entries = |deeds: &[Deed]| -> Vec<Entry> {
            let entry = |d: &Deed| (d.0, d.1, d.0, Do(d.2));
            deeds.iter().map(entry).collect()
        };
        vec![
            self.pictures("Handheld", entries(&DEEDS[..6]), cx),
            self.pictures("Channels of the handheld", entries(&DEEDS[6..]), cx),
        ]
    }

    /// The backups that a name fits, for other programs.
    pub fn find_backup(&mut self, name: &str) -> Result<PathBuf, String> {
        let all = all_backups();
        let known = |p: &&PathBuf| p.file_name().is_some_and(|n| n.to_string_lossy() == name);
        let found = all.iter().find(known).cloned();
        self.handheld.backups = Some(all);
        found.ok_or(format!("There is no backup \"{name}\""))
    }

    pub fn handheld_state(&self) -> Value {
        let state = &self.handheld;
        let table = state.timetable.as_ref();
        let time = now();
        let pass = table.map(|t| {
            let turn = |t: &Turn| {
                json!({
                    "channel": t.channel, "name": t.name, "receive_hz": t.receive, "send_hz": t.send,
                    "from": clock_at(t.from), "until": clock_at(t.until), "in_memory": t.there,
                })
            };
            let row = |row: &Vec<Turn>| {
                json!({
                    "now": turn_at(row, time).map(|t| t.channel),
                    "turns": row.iter().map(turn).collect::<Vec<_>>(),
                })
            };
            json!({
                "satellite": t.pass.satellite().name,
                "rise": format!("{} {}", date_at(t.rise), clock_at(t.rise)),
                "set": format!("{} {}", date_at(t.set), clock_at(t.set)),
                "highest_deg": t.highest.round(),
                "rises_in": compass(t.pass.azimuths[0]), "sets_in": compass(t.pass.azimuths[2]),
                "rows": t.rows.iter().map(row).collect::<Vec<_>>(),
            })
        });
        json!({
            "radios": self.handheld_list(),
            "says": self.handheld_words(),
            "by_hand": self.handheld_hint(),
            "busy": state.progress().map(|(doing, done)| json!({"doing": doing, "percent": (done * 100.0).round()})),
            "problem": state.problem,
            "firmware": state.wanted.as_ref().map(Image::version),
            "channels": state.wanted.as_ref().map(|i| i.channels().count()),
            "not_written_yet": state.changes(),
            "is_changed": state.is_changed(),
            "satellites": satellites(),
            "next_pass": pass,
            "passes": self.handheld_passes().iter().map(|p| format!("{} {}, {:.0}°", date_at(p.rise), clock_at(p.rise), p.highest)).collect::<Vec<_>>(),
            "guide": self.guide_state(),
        })
    }

    /// The same with every channel, for the tool of the MCP server.
    pub fn handheld_details(&self) -> Value {
        let mut state = self.handheld_state();
        if let Some(image) = &self.handheld.wanted {
            let channel = |(number, c): (usize, Channel)| {
                json!({
                    "number": number, "name": c.name, "receive_hz": c.receive, "send_hz": c.send,
                    "send_tone": c.send_tone.to_string(), "receive_tone": c.receive_tone.to_string(),
                    "power": power_word(c.power),
                    "wide": c.wide, "scan": c.scan,
                })
            };
            state["channel_list"] = image.channels().map(channel).collect();
            let family = image.family();
            let numbers = family.numbers();
            state["memory_of"] = json!(family.model());
            state["numbers"] = json!([numbers.start, numbers.end - 1]);
            state["name_letters"] = json!(family.letters());
            let settings = family.settings().iter();
            let settings = settings.map(|s| (s.name.to_string(), json!(image.setting(s))));
            state["settings"] = Value::Object(settings.collect());
        }
        let name = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().into_owned());
        state["backups"] = all_backups().iter().filter_map(name).collect();
        state
    }

    /// Waits a moment for a job that is nearly done, before the program ends.
    pub fn close_handheld(&mut self) {
        if let Some((job, _)) = self.handheld.job.take() {
            job.stop();
            let limit = std::time::Instant::now() + Duration::from_secs(2);
            while job.finished().is_none() && std::time::Instant::now() < limit {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

/// When each channel of a row fits. `speeds` has moments of the pass with how fast the distance grows then.
fn timetable(
    signal: &Signal,
    row: &[(usize, Channel)],
    there: bool,
    speeds: &[(f64, f64)],
) -> Vec<Turn> {
    const LIGHT: f64 = 299_792.458;
    // The higher band decides, because the shift is larger there.
    let up = signal.up.filter(|up| *up > signal.down);
    let far = |c: &Channel, speed: f64| match (up, c.send) {
        (Some(up), Some(send)) => (f64::from(send) - up * (1.0 + speed / LIGHT)).abs(),
        _ => (f64::from(c.receive) - signal.down * (1.0 - speed / LIGHT)).abs(),
    };
    let best = |speed: f64| {
        let all = row.iter().enumerate();
        let best = all.min_by(|a, b| far(&a.1.1, speed).total_cmp(&far(&b.1.1, speed)));
        best.map_or(0, |b| b.0)
    };
    if row.is_empty() {
        return Vec::new();
    }
    let mut turns: Vec<Turn> = Vec::new();
    for part in speeds.chunk_by(|a, b| best(a.1) == best(b.1)) {
        let (number, channel) = &row[best(part[0].1)];
        if let Some(last) = turns.last_mut() {
            last.until = part[0].0;
        }
        turns.push(Turn {
            channel: *number,
            there,
            name: channel.name.clone(),
            receive: channel.receive,
            send: channel.send,
            from: part[0].0,
            until: part[part.len() - 1].0,
        });
    }
    turns
}

/// Name, picture and what it does.
type Deed = (&'static str, &'static str, fn(&mut Station));

pub const DEEDS: [Deed; 13] = [
    ("Add a handheld", "plus", |s| {
        s.show_handhelds();
        s.add_handheld_here();
    }),
    ("Delete the handheld", "trash", |s| {
        s.show_handhelds();
        s.ask_remove_handheld();
    }),
    ("Read the handheld", "in", |s| {
        s.show_handhelds();
        let done = s.read_handheld();
        s.or_say(done);
    }),
    ("Write to the handheld", "out", |s| {
        s.show_handhelds();
        let done = s.write_handheld();
        s.or_say(done);
    }),
    ("Undo the changes", "prev", |s| {
        s.show_handhelds();
        s.undo_handheld();
    }),
    ("Stop the handheld", "stop", Station::stop_handheld),
    ("Put the satellite into the handheld", "sat", |s| {
        s.show_handhelds();
        s.handheld.part = Part::Satellites;
        let done = s.add_satellite_channels();
        s.tell(done);
    }),
    ("Followed satellite into the handheld", "dish", |s| {
        s.pass_to_handheld(s.tracked);
    }),
    ("Guide through the pass", "play", |s| {
        let done = s.show_guide();
        s.or_say(done);
    }),
    (
        "Print the channels of the pass",
        "print",
        Station::print_handheld_plan,
    ),
    ("New channel", "plus", |s| {
        s.show_handhelds();
        s.new_channel();
    }),
    ("Import channels", "in", |s| {
        s.file_wish = Some(FileWish::HandheldImport);
    }),
    ("Export channels", "save", |s| {
        match s.handheld.wanted.is_some() {
            true => s.file_wish = Some(FileWish::HandheldExport),
            false => s.say("Read the handheld first"),
        }
    }),
];

impl Station {
    /// Opens the guide for outside, over the whole screen.
    pub fn show_guide(&mut self) -> Result<(), String> {
        self.start_guide()?;
        self.show_handhelds();
        self.handheld.part = Part::Satellites;
        if self.phone.on {
            self.open_page(crate::phone::Page::HandheldGuide);
        }
        Ok(())
    }

    pub fn leave_guide(&mut self) {
        self.stop_guide();
        if self.phone.on && self.phone.is_at(crate::phone::Page::HandheldGuide) {
            self.go_back();
        }
    }

    fn show_handhelds(&mut self) {
        if self.screen != Screen::Handhelds {
            self.show(Screen::Handhelds);
        }
    }
}

/// The function with this name.
pub fn deed(name: &str) -> fn(&mut Station) {
    let found = DEEDS.iter().find(|d| d.0 == name);
    found.expect("a known name").2
}

fn power_word(power: Power) -> &'static str {
    match power {
        Power::High => POWERS[0],
        Power::Middle => POWERS[1],
        Power::Low => POWERS[2],
    }
}

/// What can be chosen for a channel, and the choices.
pub fn channel_choices(family: Family) -> Vec<(&'static str, Vec<&'static str>)> {
    let powers = POWERS.iter().copied();
    let powers = powers.filter(|p| *p != "Medium" || family.has_middle());
    let mut all = vec![
        (POWER, powers.collect()),
        (BROAD, BROADS.to_vec()),
        (SCANNED, SCANS.to_vec()),
    ];
    all.retain(|(name, _)| match *name {
        POWER => family.has_power(),
        SCANNED => family.can_skip(),
        _ => true,
    });
    all
}

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    Some(match name {
        KIND => kinds(),
        VOICE => VOICES.to_vec(),
        SATELLITE => satellites(),
        WIDTH => WIDTHS.to_vec(),
        POWER => POWERS.to_vec(),
        BROAD => BROADS.to_vec(),
        SCANNED => SCANS.to_vec(),
        _ => return None,
    })
}

/// How a channel is shown in the lists.
pub struct Shown {
    pub name: String,
    pub receive: String,
    pub send: String,
    pub tones: String,
}

pub fn shown(channel: &Channel) -> Shown {
    let send = match channel.send {
        None => "Receives only".into(),
        Some(send) if send == channel.receive => "Same".into(),
        Some(send) => mhz(send),
    };
    let tones = [channel.send_tone, channel.receive_tone].map(|t| t.to_string());
    Shown {
        name: channel.name.clone(),
        receive: mhz(channel.receive),
        send,
        tones: match [tones[0].as_str(), tones[1].as_str()] {
            [send, ""] => send.into(),
            ["", receive] => format!("/ {receive}"),
            [send, receive] => format!("{send} / {receive}"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn satellite(name: &str) -> &'static Satellite {
        SATELLITES.iter().find(|s| s.name == name).unwrap()
    }

    #[test]
    fn channels_of_the_space_station() {
        let all = channels_for(satellite("ISS"), 5000.0, Family::Uv5r);
        let names: Vec<&str> = all.iter().map(|c| c.name.as_str()).collect();
        let wanted = [
            "ISS R1", "ISS R2", "ISS R3", "ISS R4", "ISS R5", "ISS V1", "ISS V2", "ISS V3",
        ];
        assert_eq!(names, wanted);
        assert_eq!(
            (all[0].receive, all[0].send),
            (437_810_000, Some(145_987_500))
        );
        assert_eq!(all[0].send_tone, Tone::Ctcss(670));
        // Nobody sends on the frequency of the astronauts.
        assert!(all[5..].iter().all(|c| c.send.is_none()));
        assert_eq!(all[6].receive, 145_800_000);
        assert!(all.iter().all(|c| c.name.len() <= LONG_NAME));
    }

    #[test]
    fn a_satellite_that_has_to_be_switched_on() {
        let all = channels_for(satellite("SO-50"), 2500.0, Family::Uv5r);
        assert_eq!(all[0].name, "SO50ARM");
        assert_eq!(all[0].send_tone, Tone::Ctcss(744));
        assert_eq!(all[0].receive, 436_795_000);
        assert_eq!(all[1].name, "SO50 R1");
        assert_eq!(all.len(), 10);
        assert!(all.iter().all(|c| is_of(&c.name, "SO50")));
        assert!(!is_of("SO50 QSO", "SO50") && !is_of("ISS", "ISS") && !is_of("ISS R1", "SO50"));
    }

    #[test]
    fn only_what_a_handheld_can_hear() {
        let all = satellites();
        for (name, there) in [
            ("ISS", true),
            ("SO-50", true),
            ("AO-91", true),
            ("SONATE-2", true),
            ("QO-100", false),
            ("RS-44", false),
            ("Meteor-M2 4", false),
        ] {
            assert_eq!(all.contains(&name), there, "{name}");
        }
    }

    #[test]
    fn satellites_in_radios_with_little_room() {
        for (family, name, count) in [
            (Family::UvB5, "ISSR1", 5),
            (Family::UvK5, "ISS R1", 8),
            (Family::Uv5r, "ISS R1", 8),
        ] {
            let mut image = made_up::image_of(family);
            let iss = satellite("ISS");
            assert!(channels_of(iss, &image).is_empty());
            let made = channels_for(iss, 5000.0, family);
            assert_eq!(made.len(), count, "{family:?}");
            for (i, channel) in made.iter().enumerate() {
                let mut channel = channel.clone();
                channel.name = name_for(&channel.name, family);
                image.set_channel(50 + i, Some(&channel)).unwrap();
            }
            assert_eq!(image.channel(50).unwrap().name, name);
            let found = channels_of(iss, &image).into_iter();
            assert_eq!(found.map(|c| c.1).collect::<Vec<_>>(), made);
            assert!(channels_of(satellite("SO-50"), &image).is_empty());
            assert_eq!(satellites_in(&image), ["ISS"]);
        }
        // Only 70 cm: it hears the way down and cannot send on the way up.
        let made = channels_for(satellite("ISS"), 5000.0, Family::Bf888s);
        assert!(!made.is_empty() && made.iter().all(|c| c.send.is_none()));
    }

    #[test]
    fn times_of_a_pass() {
        let signal = &signals(satellite("AO-91"), Family::Uv5r)[0];
        let row: Vec<_> = channels_for(satellite("AO-91"), 5000.0, Family::Uv5r)
            .into_iter()
            .enumerate()
            .collect();
        let speeds: Vec<_> = (0..=600)
            .map(|t| (f64::from(t), 6.9 * ((f64::from(t) - 300.0) / 100.0).tanh()))
            .collect();
        let turns = timetable(signal, &row, true, &speeds);
        let numbers: Vec<_> = turns.iter().map(|t| t.channel).collect();
        assert_eq!(numbers, [0, 1, 2, 3, 4]);
        assert_eq!((turns[0].from, turns[4].until), (0.0, 600.0));
        assert_eq!(turn_at(&turns, 300.0).unwrap().channel, 2);
        assert_eq!(turn_at(&turns, 700.0), None);
        assert!(turns.windows(2).all(|t| t[0].until == t[1].from));
    }

    #[test]
    fn words_of_a_backup() {
        let words = backup_words(Path::new("/x/20261227_184500Z Red one.img"));
        assert_eq!(words, ("2026-12-27 18:45 UTC".into(), "Red one".into()));
        assert_eq!(
            backup_words(Path::new("old.img")),
            (String::new(), "old".into())
        );
        assert_eq!(mhz(145_987_500), "145.9875");
        assert_eq!(mhz(145_500_000), "145.500");
    }
}
