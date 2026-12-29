// SPDX-License-Identifier: MPL-2.0

//! Tables and charts of the passes, and how they leave the app as text, table, calendar or on paper.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use gpui::Context;
use perfect_sdr_logbook::write_safely;
use perfect_sdr_orbit::{Location, Orbit, Position, View as Seen, passes};

use super::{Part, View, paper};
use crate::dialogs::Item;
use crate::files::{self, Folder};
use crate::orbit::{OLD, Outlook, Pass, SATELLITES};
use crate::records::FileWish;
use crate::station::{Slider, Station, now};
use crate::words::t;

pub const SHOWS: &str = "In the sky now shows";
pub const ALL: &str = "All satellites";
pub const IN_VIEW: &str = "In view now";
pub const COUNT: &str = "Number of passes";
pub const SPAN: &str = "Schedule length";
pub const CURVE: &str = "Second curve";
pub const HEIGHT: &str = "Height";
pub const DISTANCE: &str = "Distance";
pub const AZIMUTH: &str = "Azimuth";
pub const NO_CURVE: &str = "None";
pub const SWAP: &str = "Swap elevation and azimuth";
pub const CHART: &str = "Pass chart";

/// What the schedule can show, which are also the choices for the list of passes.
pub const HOURS: [&str; 11] = [
    "1 h", "2 h", "3 h", "6 h", "12 h", "18 h", "24 h", "36 h", "48 h", "72 h", "96 h",
];
/// Choices for the list of passes. Four hours are there for those who chose them.
pub const AHEAD: &[&str] = &[
    "1 h", "2 h", "3 h", "4 h", "6 h", "12 h", "18 h", "24 h", "36 h", "48 h", "72 h", "96 h",
];

const DAY: f64 = 86_400.0;
/// Nobody knows where a satellite is after so long. The sun and the moon are easier.
const FARTHEST: [f64; 2] = [400.0 * DAY, 1200.0 * DAY];
/// Samples along the curve of a pass.
const SAMPLES: usize = 120;

pub const PART: Part = Part {
    help: &[
        (
            "In the sky now",
            "Where all satellites in the list are, as numbers. In view are those above the horizon of your station. North \
             and south say which way a satellite flies. The range rate is how fast the distance grows; it is negative \
             while a satellite comes closer. Doppler is for its first signal, or the one you listen to. A click on a line \
             follows the satellite, one on the head of a column sorts by it.",
        ),
        (
            SHOWS,
            "Which satellites the table In the sky now has: all, only those above the horizon, or also those that rise \
             within this time.",
        ),
        (
            "Next passes",
            "The coming passes of the followed satellite: when and in which direction it rises, how high it gets, and when \
             it sets. A click on a line shows that pass in the chart and on the map. The more days between the date of \
             the orbit data and a pass, the less exact its times are.",
        ),
        (
            COUNT,
            "How many passes the table Next passes has. A thousand are some months. Low passes are left out as chosen \
             under Lowest pass.",
        ),
        (
            "Schedule",
            "One line for each satellite and a bar for each pass, the higher the bar, the higher the pass. Bars below each \
             other are passes at the same time. Point at a bar to read about the pass, click on it to choose it.",
        ),
        (SPAN, "How many hours the schedule shows from now on."),
        (
            CHART,
            "How high the satellite is during a pass, and as a second curve its azimuth, height or distance. Click or drag \
             in the chart to see where the satellite is at another moment; the map and the numbers show the same moment.",
        ),
        (
            CURVE,
            "What the second curve of the chart of a pass shows, with its scale at the right.",
        ),
        (
            SWAP,
            "Shows the azimuth as the large curve of the chart, with its scale at the left, and the elevation as the \
             second curve in its place.",
        ),
        (
            "Take the table along",
            "Copies the table that is shown as text, saves it as text or as a CSV file for a spreadsheet, or prints it \
             together with the chart. Calendar saves the passes as a file that calendars on phones and computers open.",
        ),
    ],
    options: &[
        (SHOWS, ALL),
        (COUNT, "50"),
        (SPAN, "24 h"),
        (CURVE, AZIMUTH),
    ],
    switches: &[(CHART, true), (SWAP, false)],
    texts: &[],
    typed: &[],
    entries: |name| match name {
        SHOWS => Some(vec![
            ALL,
            IN_VIEW,
            "Within 10 min",
            "Within 30 min",
            "Within 60 min",
        ]),
        COUNT => Some(vec!["10", "20", "50", "100", "500", "1000"]),
        SPAN => Some(HOURS.to_vec()),
        CURVE => Some(vec![AZIMUTH, HEIGHT, DISTANCE, NO_CURVE]),
        _ => None,
    },
    settings: || {
        vec![
            ("Tables and charts", Item::Heading),
            (SHOWS, Item::Options),
            (COUNT, Item::Options),
            (SPAN, Item::Options),
            (CHART, Item::Check),
            (CURVE, Item::Options),
            (SWAP, Item::Check),
        ]
    },
    functions: &[
        ("Next pass", "Satellites", "Next passes", |s| s.step_pass(1)),
        ("Previous pass", "Satellites", "Next passes", |s| {
            s.step_pass(-1)
        }),
        ("Copy satellite table", "Satellites", TAKE, |s| {
            s.take_along(Way::Copy)
        }),
        ("Save satellite table as text", "Satellites", TAKE, |s| {
            s.take_along(Way::Text)
        }),
        ("Save satellite table as CSV", "Satellites", TAKE, |s| {
            s.take_along(Way::Csv)
        }),
        ("Save passes for a calendar", "Satellites", TAKE, |s| {
            s.take_along(Way::Calendar)
        }),
        ("Print satellite table", "Satellites", TAKE, |s| {
            s.take_along(Way::Print)
        }),
        ("Print satellite map and pass", "Satellites", TAKE, |s| {
            s.take_along(Way::PrintMap)
        }),
    ],
    follow: |s, _| {
        s.sky.look_ahead(s.hours() * 3600.0);
        s.follow_moment();
    },
};

/// The key of the text that explains the buttons below.
pub const TAKE: &str = "Take the table along";

/// How a table leaves the app.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    Copy,
    Text,
    Csv,
    Calendar,
    Print,
    PrintMap,
}

impl Way {
    pub const BUTTONS: [(Way, &'static str); 5] = [
        (Way::Copy, "Copy"),
        (Way::Text, "Save as text"),
        (Way::Csv, "Save as CSV"),
        (Way::Calendar, "Calendar"),
        (Way::Print, "Print"),
    ];

    fn ending(self) -> &'static str {
        match self {
            Way::Copy | Way::Text => "txt",
            Way::Csv => "csv",
            Way::Calendar => "ics",
            Way::Print | Way::PrintMap => "pdf",
        }
    }
}

/// A file that waits for the person to say where it goes.
struct Waiting {
    name: String,
    bytes: Vec<u8>,
    print: bool,
}

// Calculating

/// Which passes are wanted.
#[derive(Clone)]
pub struct Question {
    pub orbits: Vec<(usize, Arc<Orbit>)>,
    pub home: Location,
    pub from: f64,
    pub until: f64,
    /// Passes that stay below this are left out.
    pub lowest: f64,
    /// So many of each satellite.
    pub count: usize,
}

impl Question {
    /// Whether only the time went on.
    fn is_like(&self, other: &Self) -> bool {
        type Known = (usize, Arc<Orbit>);
        let same = |(a, b): (&Known, &Known)| a.0 == b.0 && a.1.epoch == b.1.epoch;
        self.home == other.home
            && self.lowest == other.lowest
            && self.count == other.count
            && ((self.until - self.from) - (other.until - other.from)).abs() < 1.0
            && self.orbits.len() == other.orbits.len()
            && self.orbits.iter().zip(&other.orbits).all(same)
    }

    /// Tells the passes in small parts, until nobody listens any more.
    fn answer(&self, sender: &Sender<Vec<Pass>>) {
        const PART: f64 = 5.0 * DAY;
        for (satellite, orbit) in self.orbits.iter().filter(|o| !o.1.stationary) {
            let (mut start, mut count, mut last) = (self.from, 0, f64::MIN);
            while start < self.until && count < self.count {
                let end = (start + PART).min(self.until);
                let mut part = passes(orbit, &self.home, start, end);
                // One that runs over the end of a part is found in both.
                part.retain(|p| p.rise > last);
                last = part.last().map_or(last, |p| p.set);
                part.retain(|p| p.highest >= self.lowest);
                part.truncate(self.count - count);
                count += part.len();
                let part = part.into_iter();
                let part = part.map(|p| Pass::new(usize::MAX, *satellite, p)).collect();
                if sender.send(part).is_err() {
                    return;
                }
                start = end;
            }
        }
    }
}

/// Passes that a thread calculates. They stay until something else is asked, and are calculated again after some minutes.
#[derive(Default)]
pub struct Work {
    asked: Option<Question>,
    found: Vec<Pass>,
    /// What has come of an answer that is not complete.
    coming: Vec<Pass>,
    answer: Option<Receiver<Vec<Pass>>>,
    /// Another question than before, so that an incomplete answer is better than the last one.
    other: bool,
}

impl Work {
    pub fn ask(&mut self, question: Question) {
        self.follow();
        let old = self.asked.as_ref().filter(|a| a.is_like(&question));
        if old.is_some_and(|a| (0.0..600.0).contains(&(question.from - a.from))) {
            return;
        }
        self.other = old.is_none();
        self.coming.clear();
        if self.other {
            self.found.clear();
        }
        let (sender, answer) = channel();
        let asked = question.clone();
        std::thread::spawn(move || asked.answer(&sender));
        (self.asked, self.answer) = (Some(question), Some(answer));
    }

    /// Takes what is there by now.
    pub fn follow(&mut self) {
        while let Some(answer) = &self.answer {
            match answer.try_recv() {
                Ok(part) => self.coming.extend(part),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.answer = None;
                    self.found = std::mem::take(&mut self.coming);
                    self.found.sort_by(|a, b| a.rise.total_cmp(&b.rise));
                }
            }
        }
    }

    /// Waits a moment for the answer, for programs that ask only once.
    pub fn wait(&mut self, most: Duration) {
        let end = Instant::now() + most;
        self.follow();
        while self.is_busy() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(2));
            self.follow();
        }
    }

    pub fn is_busy(&self) -> bool {
        self.answer.is_some()
    }

    pub fn passes(&self) -> &[Pass] {
        match self.other && self.is_busy() {
            true => &self.coming,
            false => &self.found,
        }
    }
}

// What is shown

/// Where a satellite is during a pass.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub time: f64,
    pub azimuth: f64,
    pub elevation: f64,
    pub height: f64,
    pub distance: f64,
}

/// What a curve was calculated from: satellite, rise, set, date of the elements and the place.
type Key = (usize, [u64; 5]);

#[derive(Default)]
pub struct Tables {
    /// Passes of the followed satellite, of all satellites, and what another program asked for.
    pub next: Work,
    pub all: Work,
    pub asked: Work,
    /// The column that the table of the sky is sorted by, and whether the largest is first.
    pub sort: Option<(usize, bool)>,
    curve: RefCell<Option<(Key, Rc<Vec<Spot>>)>>,
    /// The mouse holds the moment in a chart.
    pub holds: bool,
    /// The pass in the schedule that the mouse points at, and the time there.
    pub over: Option<Pass>,
    pub pointer: Option<f64>,
    waiting: Option<Waiting>,
}

/// A satellite in the table of the sky.
#[derive(Clone, Copy)]
pub struct Here {
    pub satellite: usize,
    pub at: Option<Position>,
    pub seen: Option<Seen>,
    /// The pass that is running or comes next.
    pub pass: Option<Pass>,
    /// It stands still, in view or not.
    pub fixed: Option<bool>,
    /// In kHz.
    pub doppler: Option<f64>,
}

impl Here {
    pub fn is_up(&self) -> bool {
        self.seen.is_some_and(|v| v.elevation > 0.0)
    }
}

pub struct Column {
    /// Above the column, and where that is not clear alone.
    pub name: &'static str,
    /// Nothing for one that a spreadsheet does not need.
    pub long: &'static str,
    pub unit: &'static str,
    pub width: f32,
    pub right: bool,
    /// On a narrow screen the columns with the highest numbers are left out.
    pub rank: u8,
}

const fn column(
    name: &'static str,
    long: &'static str,
    unit: &'static str,
    width: f32,
    rank: u8,
) -> Column {
    Column {
        name,
        long,
        unit,
        width,
        right: false,
        rank,
    }
}

const fn number(
    name: &'static str,
    long: &'static str,
    unit: &'static str,
    width: f32,
    rank: u8,
) -> Column {
    Column {
        right: true,
        ..column(name, long, unit, width, rank)
    }
}

impl Column {
    /// For a table that is only printed.
    pub const fn plain(name: &'static str) -> Self {
        column(name, name, "", 80.0, 0)
    }

    /// What stands above it. Degrees are in the cells, and the kind of time is said once for all.
    pub fn head(&self) -> String {
        match self.unit {
            "" | "°" | "UTC" | "local" => self.name.into(),
            unit => format!("{}, {unit}", self.name),
        }
    }
}

/// A table that leaves the app.
pub struct Sheet {
    pub title: String,
    pub notes: Vec<String>,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<String>>,
}

impl Sheet {
    /// Head and lines, every column as wide as it has to be.
    pub fn lines(&self) -> Vec<String> {
        let head = self.columns.iter().map(|c| t(c.head()).to_string());
        let mut all: Vec<Vec<String>> = vec![head.collect()];
        for row in &self.rows {
            all.push(row.iter().map(|c| t(c.clone()).to_string()).collect());
        }
        let long = |text: &String| text.chars().count();
        let widths: Vec<usize> = (0..self.columns.len())
            .map(|i| all.iter().map(|r| long(&r[i])).max().unwrap_or(0))
            .collect();
        let line = |cells: &Vec<String>| {
            let cells = cells.iter().zip(&self.columns).zip(&widths);
            let cells = cells.map(|((cell, column), width)| match column.right {
                true => format!("{cell:>width$}"),
                false => format!("{cell:<width$}"),
            });
            cells.collect::<Vec<_>>().join("  ").trim_end().to_string()
        };
        all.iter().map(line).collect()
    }

    pub fn text(&self) -> String {
        let mut lines = vec![t(self.title.clone()).to_string()];
        lines.extend(self.notes.iter().map(|n| t(n.clone()).to_string()));
        lines.push(String::new());
        lines.extend(self.lines());
        lines.join("\n") + "\n"
    }

    /// For a spreadsheet or another program, so it is always in English, and the numbers have no signs behind them.
    pub fn csv(&self) -> String {
        // A column without a long name says nothing that is not in another one.
        let wanted = |i: usize| !self.columns[i].long.is_empty();
        let cell = |text: &str| match text.contains([',', '"', '\n']) {
            true => format!("\"{}\"", text.replace('"', "\"\"")),
            false => text.to_string(),
        };
        let head = self.columns.iter().filter(|c| !c.long.is_empty());
        let head = head.map(|c| match c.unit {
            "" => c.long.to_string(),
            "°" => format!("{} (degrees)", c.long),
            unit => format!("{} ({unit})", c.long),
        });
        let mut lines = vec![head.collect::<Vec<_>>().join(",")];
        for row in &self.rows {
            let cells = row.iter().enumerate().filter(|(i, _)| wanted(*i));
            let cells = cells.map(|(_, c)| cell(c.trim_end_matches('°')));
            lines.push(cells.collect::<Vec<_>>().join(","));
        }
        lines.join("\r\n") + "\r\n"
    }
}

/// How long until something, and how long a pass is: 5:03, 1:05:03 or 2 d 4 h.
pub fn span(seconds: f64) -> String {
    let hours = (seconds / 3600.0) as u64;
    match hours {
        0..=23 => crate::satellites::minutes(seconds),
        _ => format!("{} d {} h", hours / 24, hours % 24),
    }
}

/// Passes as a file for calendars (iCalendar, RFC 5545). `texts` are name and description of each.
pub fn calendar(passes: &[Pass], texts: impl Fn(&Pass) -> (String, String), made: f64) -> String {
    let stamp = |time: f64| {
        let time = crate::station::date_at(time) + "T" + &crate::station::clock_at(time) + "Z";
        time.replace(['-', ':'], "")
    };
    let clean = |text: String| {
        let text = text.replace('\\', "\\\\").replace('\n', "\\n");
        text.replace(',', "\\,").replace(';', "\\;")
    };
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".into(),
        "PRODID:-//Perfect SDR//Satellite passes//EN".into(),
    ];
    for pass in passes {
        let (name, about) = texts(pass);
        let number = SATELLITES[pass.satellite].number;
        lines.extend([
            "BEGIN:VEVENT".to_string(),
            format!("UID:{number}-{:.0}@perfect-sdr", pass.top / 60.0),
            format!("DTSTAMP:{}", stamp(made)),
            format!("DTSTART:{}", stamp(pass.rise)),
            format!("DTEND:{}", stamp(pass.set)),
            format!("SUMMARY:{}", clean(name)),
            format!("DESCRIPTION:{}", clean(about)),
            "TRANSP:TRANSPARENT".into(),
            "END:VEVENT".into(),
        ]);
    }
    lines.push("END:VCALENDAR".into());
    lines.iter().map(|l| folded(l) + "\r\n").collect()
}

/// Calendars want at most 75 bytes in a line. The rest goes on in the next one after a space.
fn folded(line: &str) -> String {
    let (mut all, mut length) = (String::new(), 0);
    for c in line.chars() {
        if length + c.len_utf8() > 74 {
            all += "\r\n ";
            length = 1;
        }
        all.push(c);
        length += c.len_utf8();
    }
    all
}

/// North or south, the way a satellite flies.
pub fn heading(at: &Position) -> &'static str {
    match at.northbound() {
        true => "North",
        false => "South",
    }
}

/// The point below a satellite, such as 41.2° N, 28.9° E.
pub fn ground(at: &Position) -> String {
    let side = |degrees: f64, names: [&str; 2]| {
        let name = names[usize::from(degrees < 0.0)];
        format!("{:.1}° {name}", degrees.abs())
    };
    format!(
        "{}, {}",
        side(at.latitude, ["N", "S"]),
        side(at.longitude, ["E", "W"])
    )
}

impl Station {
    pub fn schedule_hours(&self) -> f64 {
        let hours = self.option(SPAN).trim_end_matches(" h").parse();
        hours.unwrap_or(24.0)
    }

    /// The orbits of these satellites from the moment that is shown.
    pub fn question(&self, satellites: &[usize], span: f64) -> Option<Question> {
        let orbits = satellites.iter();
        let from = self.sky_time();
        Some(Question {
            orbits: orbits
                .filter_map(|i| Some((*i, self.sky.shared_orbit(*i)?)))
                .collect(),
            home: self.sky.home()?,
            from,
            until: from + span,
            lowest: self.lowest_pass(),
            count: usize::MAX,
        })
    }

    /// The question for the next passes of one satellite.
    pub fn next_question(&self, satellite: usize, count: usize) -> Option<Question> {
        let far = FARTHEST[usize::from(SATELLITES[satellite].is_body())];
        let mut question = self.question(&[satellite], far)?;
        question.count = count;
        Some(question)
    }

    /// Keeps the table of the next passes up to date while it is shown.
    pub fn ask_next_passes(&mut self) {
        let count = self.option(COUNT).parse().unwrap_or(50);
        match self.next_question(self.tracked, count) {
            Some(question) => self.sat.tables.next.ask(question),
            None => self.sat.tables.next = Work::default(),
        }
    }

    /// The same for the passes of all satellites.
    pub fn ask_schedule(&mut self) {
        // The table of the sky wants to know when they rise too.
        let hours = match self.sat.view {
            View::Schedule => self.schedule_hours(),
            _ => 24.0,
        };
        match self.question(&self.satellites_wanted(), hours * 3600.0) {
            Some(question) => self.sat.tables.all.ask(question),
            None => self.sat.tables.all = Work::default(),
        }
    }

    pub fn next_passes(&self) -> Vec<Pass> {
        let (time, tracked) = (self.sky_time(), self.tracked);
        let all = self.sat.tables.next.passes().iter();
        all.filter(|p| p.satellite == tracked && p.set > time)
            .copied()
            .collect()
    }

    /// Passes of the schedule, in the order they rise.
    pub fn schedule_passes(&self) -> Vec<Pass> {
        let time = self.sky_time();
        let end = time + self.schedule_hours() * 3600.0;
        let all = self.sat.tables.all.passes().iter();
        all.filter(|p| p.set > time && p.rise < end)
            .filter(|p| self.has_satellite(p.satellite))
            .copied()
            .collect()
    }

    /// Whether the orbit data is too old, or too new, for this moment.
    pub fn is_doubtful(&self, satellite: usize, time: f64) -> bool {
        !SATELLITES[satellite].is_body()
            && self
                .sky
                .orbit(satellite)
                .is_some_and(|o| (time - o.epoch).abs() > OLD)
    }

    /// What to say about passes that the orbit data does not reach.
    pub fn doubt(&self, passes: &[Pass]) -> Option<String> {
        let first = passes
            .iter()
            .find(|p| self.is_doubtful(p.satellite, p.rise))?;
        Some(format!(
            "From {} on the passes are more than two weeks away from the date of the orbit data. Their times can be \
             wrong by minutes.",
            self.sat_date(first.rise)
        ))
    }

    /// Chooses a pass, also one that is weeks away.
    pub fn choose_sat_pass(&mut self, pass: &Pass) {
        if pass.satellite != self.tracked {
            self.track(pass.satellite);
        }
        self.pass = self.sky.keep(pass);
        self.tablet.ahead = false;
    }

    /// Goes to the next pass of the followed satellite, or to the one before.
    pub fn step_pass(&mut self, by: isize) {
        let mut all = self.next_passes();
        if all.is_empty() {
            let passes = self.sky.passes(now());
            all = passes
                .filter(|p| p.satellite == self.tracked)
                .copied()
                .collect();
        }
        let here = self.pass_in_view();
        let here = here.and_then(|h| all.iter().position(|p| p.is_same(&h)));
        let to = match here {
            Some(i) => i.checked_add_signed(by).unwrap_or(0),
            None => 0,
        };
        if let Some(pass) = all.get(to.min(all.len().saturating_sub(1))) {
            self.choose_sat_pass(&pass.clone());
        }
    }

    /// The moment in the pass that is chosen, or now while it runs.
    pub fn moment_of(&self, pass: &Pass) -> Option<f64> {
        let time = self.sky_time();
        if self.tablet.ahead {
            let part = f64::from(self.value(Slider::PassTime)) / 100.0;
            return Some(pass.rise + (pass.set - pass.rise) * part);
        }
        (pass.rise..pass.set).contains(&time).then_some(time)
    }

    pub fn spot_at(&self, satellite: usize, time: f64) -> Option<Spot> {
        let at = self.sky.at(satellite, time)?;
        let seen = at.seen_from(&self.sky.home()?);
        Some(Spot {
            time,
            azimuth: seen.azimuth,
            elevation: seen.elevation.max(0.0),
            height: at.height,
            distance: seen.distance,
        })
    }

    /// The way of a pass through the sky. It is calculated once for each.
    pub fn curve(&self, pass: &Pass) -> Rc<Vec<Spot>> {
        let home = self.sky.home();
        let epoch = self.sky.orbit(pass.satellite).map_or(0.0, |o| o.epoch);
        let place = home.map_or((0.0, 0.0), |h| (h.latitude, h.longitude));
        let key = [pass.rise, pass.set, epoch, place.0, place.1].map(f64::to_bits);
        let key = (pass.satellite, key);
        let mut kept = self.sat.tables.curve.borrow_mut();
        if let Some((_, curve)) = kept.as_ref().filter(|k| k.0 == key) {
            return curve.clone();
        }
        let part = |i: usize| pass.rise + (pass.set - pass.rise) * i as f64 / SAMPLES as f64;
        let spots = (0..=SAMPLES).filter_map(|i| self.spot_at(pass.satellite, part(i)));
        let curve = Rc::new(spots.collect::<Vec<_>>());
        *kept = Some((key, curve.clone()));
        curve
    }

    // The sky now

    /// Shift in kHz of what is heard from a satellite, or of its first signal.
    pub fn doppler_of(&self, satellite: usize, seen: &Seen) -> Option<f64> {
        let known = &SATELLITES[satellite];
        let tuned = Some(self.listened_mhz());
        let tuned = tuned.filter(|f| satellite == self.tracked && known.channel_at(*f).is_some());
        let mhz = tuned.or(known.channels.first().map(|c| c.down))?;
        Some(seen.doppler(mhz) * 1e3)
    }

    /// All satellites of the list, those in view first and then as they rise, or as the person wants it.
    pub fn sky_rows(&self) -> Vec<Here> {
        let time = self.sky_time();
        // The passes that are known all the time are only those from now on.
        let live = (time - now()).abs() < 1.0;
        let within = self.option(SHOWS);
        let most = match within {
            ALL => f64::INFINITY,
            IN_VIEW => 0.0,
            text => {
                let number = text.split(' ').find_map(|w| w.parse::<f64>().ok());
                number.unwrap_or(0.0) * 60.0
            }
        };
        let mut rows: Vec<Here> = self
            .satellites_wanted()
            .into_iter()
            .map(|satellite| {
                let at = self.sky.at(satellite, time);
                let seen = self.sky.view(satellite, time);
                let fixed = self.sky.orbit(satellite).is_some_and(|o| o.stationary);
                let next = || {
                    let mut all = self.sat.tables.all.passes().iter();
                    all.find(|p| p.satellite == satellite && p.set > time)
                        .copied()
                };
                Here {
                    satellite,
                    at,
                    seen,
                    pass: match self.sky.outlook(satellite, time) {
                        Outlook::Pass(pass) if live => Some(*pass),
                        _ if live => None,
                        _ => next(),
                    },
                    fixed: seen.filter(|_| fixed).map(|v| v.elevation > 0.0),
                    doppler: seen.and_then(|v| self.doppler_of(satellite, &v)),
                }
            })
            .filter(|h| {
                let soon = |p: Pass| p.rise - time <= most;
                most.is_infinite() || h.is_up() || most > 0.0 && h.pass.is_some_and(soon)
            })
            .collect();
        let rise = |h: &Here| match (h.is_up(), &h.pass) {
            (true, Some(p)) => (0, p.set),
            (true, None) => (1, 0.0),
            (_, Some(p)) => (2, p.rise),
            _ => (3, 0.0),
        };
        rows.sort_by(|a, b| {
            let (a, b) = (rise(a), rise(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        });
        if let Some((column, down)) = self.sat.tables.sort {
            let value = |h: &Here| -> Option<f64> {
                Some(match column {
                    2 => h.seen?.azimuth,
                    3 => h.seen?.elevation,
                    4 => f64::from(u8::from(h.at?.northbound())),
                    5 if h.is_up() => 0.0,
                    5 => h.pass?.rise,
                    6 => h.pass?.set,
                    7 => h.at?.latitude,
                    8 => h.at?.longitude,
                    9 => h.seen?.distance,
                    10 => h.at?.height,
                    11 => h.seen?.speed,
                    _ => h.doppler?,
                })
            };
            rows.sort_by(|a, b| {
                let order = match column {
                    0 => b.is_up().cmp(&a.is_up()),
                    1 => {
                        let name = |h: &Here| SATELLITES[h.satellite].name.to_lowercase();
                        name(a).cmp(&name(b))
                    }
                    // Those of which nothing is known are always last.
                    _ => match (value(a), value(b)) {
                        (Some(a), Some(b)) => a.total_cmp(&b),
                        (a, b) => return b.is_some().cmp(&a.is_some()),
                    },
                };
                if down { order.reverse() } else { order }
            });
        }
        rows
    }

    /// Sorts by a column, then the other way around, then as at first.
    pub fn sort_sky(&mut self, column: usize) {
        self.sat.tables.sort = match self.sat.tables.sort {
            Some((c, false)) if c == column => Some((column, true)),
            Some((c, true)) if c == column => None,
            _ => Some((column, false)),
        };
    }

    pub fn sky_columns(&self) -> Vec<Column> {
        let (far, fast) = (self.sat_length_unit(), self.sat_speed_unit());
        vec![
            column("", "In view", "", 16.0, 0),
            column("Satellite", "Satellite", "", 108.0, 0),
            number("Azimuth", "Azimuth", "°", 60.0, 0),
            number("Elevation", "Elevation", "°", 66.0, 0),
            number("Direction", "Direction", "", 64.0, 5),
            number("Rises in", "Rises in", "", 68.0, 1),
            number("Sets in", "Sets in", "", 68.0, 2),
            number("Latitude", "Latitude", "°", 58.0, 7),
            number("Longitude", "Longitude", "°", 68.0, 7),
            number("Distance", "Distance", far, 88.0, 3),
            number("Height", "Height", far, 72.0, 6),
            number("Range rate", "Range rate", fast, 106.0, 8),
            number("Doppler", "Doppler", "kHz", 84.0, 4),
        ]
    }

    pub fn sky_cells(&self, h: &Here) -> Vec<String> {
        let time = self.sky_time();
        let degrees = |n: Option<f64>| n.map_or(String::new(), |n| format!("{n:.1}°"));
        let (up, pass) = (h.is_up(), h.pass);
        let far = |km: Option<f64>| {
            let number = km.map(|km| format!("{:.0}", self.sat_length(km)));
            number.unwrap_or_default()
        };
        let rises = match (up, pass, h.fixed) {
            (true, ..) => String::new(),
            (_, Some(p), _) => span(p.rise - time),
            (.., Some(false)) => "Never".into(),
            _ if h.at.is_none() => "No data".into(),
            _ => String::new(),
        };
        let sets = match (pass, h.fixed) {
            (Some(p), _) => span(p.set - time),
            (_, Some(true)) => "Never".into(),
            _ => String::new(),
        };
        let fixed = h.fixed.is_some();
        vec![
            if up { "Yes" } else { "" }.into(),
            SATELLITES[h.satellite].name.into(),
            degrees(h.seen.map(|v| v.azimuth)),
            degrees(h.seen.map(|v| v.elevation)),
            h.at.filter(|_| !fixed)
                .map_or(String::new(), |at| heading(&at).into()),
            rises,
            sets,
            degrees(h.at.map(|p| p.latitude)),
            degrees(h.at.map(|p| p.longitude)),
            far(h.seen.map(|v| v.distance)),
            far(h.at.map(|p| p.height)),
            h.seen.map_or(String::new(), |v| {
                format!("{:+.2}", self.sat_length(v.speed))
            }),
            h.doppler.map_or(String::new(), |d| format!("{d:+.2}")),
        ]
    }

    // Passes

    /// `every` if it is about several satellites.
    pub fn pass_columns(&self, every: bool) -> Vec<Column> {
        let zone = self.sat_zone();
        let mut all = vec![
            column("Satellite", "Satellite", "", 118.0, 0),
            column("Day", "", "", 46.0, 3),
            column("Date", "Date", "", 96.0, 0),
            column("Rise", "Rise", zone, 56.0, 0),
            number("Azimuth", "Azimuth at rise", "°", 70.0, 4),
            number("Highest", "Highest elevation", "°", 76.0, 0),
            number("At", "Time of highest", zone, 62.0, 6),
            number("Azimuth", "Azimuth at highest", "°", 70.0, 7),
            number("Set", "Set", zone, 62.0, 1),
            number("Azimuth", "Azimuth at set", "°", 70.0, 5),
            number("Length", "Length", "min", 70.0, 2),
            number("Record", "Recorded", "", 76.0, 0),
            number("Alarm", "Alarm", "", 56.0, 1),
        ];
        // Minutes and seconds need no unit above them.
        all[10].unit = "";
        if !every {
            all.remove(0);
        }
        all
    }

    pub fn pass_cells(&self, p: &Pass, every: bool) -> Vec<String> {
        let [rise, top, set] = p.azimuths.map(|a| format!("{a:.0}°"));
        let mut all = vec![
            p.satellite().name.to_string(),
            self.sat_weekday(p.rise).into(),
            self.sat_date(p.rise),
            self.sat_minute(p.rise),
            rise,
            format!("{:.0}°", p.highest),
            self.sat_minute(p.top),
            top,
            self.sat_minute(p.set),
            set,
            span(p.set - p.rise),
            if self.will_record(p) { "Yes" } else { "" }.into(),
            self.pass_alarm(p).map_or("", |_| "Yes").into(),
        ];
        if !every {
            all.remove(0);
        }
        all
    }

    /// Where the station is and what the times are, for a table that leaves the app.
    fn sheet_notes(&self, satellite: Option<usize>) -> Vec<String> {
        let place = self.sky.home().map_or(String::new(), |h| h.grid());
        let time = self.sky_time();
        let mut notes = vec![format!(
            "Seen from {place}, {} {} {}",
            self.sat_date(time),
            self.sat_minute(time),
            self.sat_zone()
        )];
        notes.extend(satellite.map(|i| self.orbit_note(i)));
        notes
    }

    pub fn sky_sheet(&self) -> Sheet {
        let rows = self.sky_rows();
        Sheet {
            title: "Satellites in the sky now".into(),
            notes: self.sheet_notes(None),
            columns: {
                let mut columns = self.sky_columns();
                columns[0].name = "In view";
                columns
            },
            rows: rows.iter().map(|h| self.sky_cells(h)).collect(),
        }
    }

    pub fn pass_sheet(&self, passes: &[Pass], satellite: Option<usize>) -> Sheet {
        let every = satellite.is_none();
        let mut notes = self.sheet_notes(satellite);
        notes.extend(self.doubt(passes));
        Sheet {
            title: match satellite {
                Some(i) => format!("Next passes of {}", SATELLITES[i].name),
                None => "Passes of all satellites".into(),
            },
            notes,
            columns: self.pass_columns(every),
            rows: passes.iter().map(|p| self.pass_cells(p, every)).collect(),
        }
    }

    // Leaving the app

    /// The passes that the open view is about.
    fn passes_here(&self) -> Vec<Pass> {
        match self.sat.view {
            View::Now => self.sky_rows().into_iter().filter_map(|h| h.pass).collect(),
            View::Schedule => self.schedule_passes(),
            _ => self.next_passes(),
        }
    }

    pub fn sheet_here(&self) -> Sheet {
        match self.sat.view {
            View::Now => self.sky_sheet(),
            View::Schedule => self.pass_sheet(&self.schedule_passes(), None),
            _ => self.pass_sheet(&self.next_passes(), Some(self.tracked)),
        }
    }

    pub fn pass_calendar(&self, passes: &[Pass]) -> String {
        let texts = |p: &Pass| {
            let [rise, top, set] = p.azimuths.map(|a| format!("{a:.0}°"));
            let name = format!("{}, up to {:.0}°", p.satellite().name, p.highest);
            let about =
                format!("Azimuth {rise} at the rise, {top} at the highest point, {set} at the set");
            (t(name).to_string(), t(about).to_string())
        };
        calendar(passes, texts, now())
    }

    /// Copies, saves or prints the table that is shown.
    pub fn take_along(&mut self, way: Way) {
        // From the search the view may not have been open yet.
        let count = Duration::from_secs(3);
        match self.sat.view {
            View::Schedule | View::Now => {
                self.ask_schedule();
                self.sat.tables.all.wait(count);
            }
            _ => {
                self.ask_next_passes();
                self.sat.tables.next.wait(count);
            }
        }
        let bytes = match way {
            Way::Copy => {
                self.copy = Some(self.sheet_here().text());
                return;
            }
            Way::Text => self.sheet_here().text().into_bytes(),
            Way::Csv => self.sheet_here().csv().into_bytes(),
            Way::Calendar => self.pass_calendar(&self.passes_here()).into_bytes(),
            Way::Print => self.printed_table(),
            Way::PrintMap => self.printed_map(),
        };
        let what = match self.sat.view {
            _ if way == Way::PrintMap => format!("Map of {}", SATELLITES[self.tracked].name),
            View::Now => "Satellites now".into(),
            View::Schedule => "Satellite passes".into(),
            _ => format!("Passes of {}", SATELLITES[self.tracked].name),
        };
        let time = self.sky_time();
        let minute = self.sat_minute(time).replace(':', "");
        let name = files::clean(&format!("{what} {} {minute}", self.sat_date(time)));
        self.sat.tables.waiting = Some(Waiting {
            name: format!("{name}.{}", way.ending()),
            bytes,
            print: matches!(way, Way::Print | Way::PrintMap),
        });
        self.file_wish = Some(FileWish::Table);
    }

    /// Prints another table, with the chart of its pass above it.
    pub fn hand_over_sheet(&mut self, name: &str, sheet: Sheet, pass: &Pass) {
        let mut page = paper::Pages::new(sheet);
        page.chart(self, pass);
        page.table();
        self.sat.tables.waiting = Some(Waiting {
            name: format!("{name}.pdf"),
            bytes: page.file(),
            print: true,
        });
        self.file_wish = Some(FileWish::Table);
    }

    /// What the file is called that waits to be saved.
    pub fn table_name(&self) -> Option<String> {
        Some(self.sat.tables.waiting.as_ref()?.name.clone())
    }

    /// Writes it where the person wants it.
    pub fn save_table(&mut self, path: &Path) -> Result<String, String> {
        let file = self.sat.tables.waiting.take();
        let file = file.ok_or("There is no table to save")?;
        write_safely(path, &file.bytes)
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        Ok(format!("Saved in {}", path.display()))
    }

    /// Writes it into a folder under its own name.
    pub fn write_table(&mut self, folder: &Path) -> Result<PathBuf, String> {
        let name = self.table_name().ok_or("There is no table to save")?;
        let (name, ending) = name.rsplit_once('.').unwrap_or((&name, "txt"));
        let path = files::free(folder, name, ending);
        self.save_table(&path)?;
        Ok(path)
    }

    /// Hands the file that waits to the printer, if it is one for it.
    pub fn print_table(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.sat.tables.waiting.as_ref().is_some_and(|w| w.print) {
            return false;
        }
        let done = files::folder(Folder::Documents)
            .and_then(|folder| self.write_table(&folder))
            .and_then(|path| {
                let printed = self.print_file(&path, cx)?;
                Ok(format!("Saved in {}{printed}", path.display()))
            });
        self.tell(done);
        cx.notify();
        true
    }

    fn printed_table(&self) -> Vec<u8> {
        let mut page = paper::Pages::new(self.sheet_here());
        match self.sat.view {
            View::Now => page.map(self, None),
            View::Schedule => page.schedule(self),
            _ => {
                if let Some(pass) = self.pass_in_view() {
                    page.chart(self, &pass);
                }
            }
        }
        page.table();
        page.file()
    }

    /// The map with the followed satellite, the chart of the pass and the next passes.
    fn printed_map(&self) -> Vec<u8> {
        let passes = self.next_passes();
        let some = &passes[..passes.len().min(10)];
        let mut page = paper::Pages::new(self.pass_sheet(some, Some(self.tracked)));
        page.map(self, Some(self.tracked));
        if let Some(pass) = self.pass_in_view() {
            page.chart(self, &pass);
        }
        page.table();
        page.file()
    }
}
