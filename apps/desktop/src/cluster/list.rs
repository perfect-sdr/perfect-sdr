// SPDX-License-Identifier: MPL-2.0

//! The list of spots: which columns it has, how it is sorted, and what stands in it. What can be done with a spot is in
//! `deeds.rs`, the own filters are in `filters.rs`.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use gpui::{Pixels, Point};
use perfect_sdr_cluster::{Facts, Filter, Member, Spot, Thing, Wants};
use perfect_sdr_entity::{Status, Way};

use crate::screen::mhz;
use crate::station::*;
use crate::theme::wide;
use crate::words;

use super::{Worked, deeds, filters};

/// Texts that keep the columns with their widths, one for large screens and one for phones, which have another list.
pub const COLUMNS: &str = "Spot columns";
pub const PHONE_COLUMNS: &str = "Spot columns of a phone";
/// The column by which the list is sorted, with "down" behind it for the other way. Empty is the newest first.
pub const ORDER: &str = "Spot order";
/// Callsigns that are left out, as a station and as one that heard it.
pub const LEFT_OUT: &str = "Left out spots";
/// What has to be new for the logbook, as [`Wants`] writes it.
pub const WANTS: &str = "Spots new for the log";
pub const CONTINENT: &str = "Spot continent";
pub const HEARD_IN: &str = "Spots heard in";
pub const NO_DOUBTFUL: &str = "No doubtful spots";

pub const CLICK: &str = "Click on a spot";
pub const TUNES: &str = "Tunes and fills the log line";
pub const LOOKS_UP: &str = "Only looks it up, twice tunes";
pub const KEEP_MODE: &str = "Keep the mode";
pub const TURNS: &str = "Turn the antenna by itself";
pub const SPLITS: &str = "Split from the comment";

pub const SIZE: &str = "Spot text size";
pub const ZERO: &str = "Slashed zero";
pub const STRIPES: &str = "Alternate rows";
pub const COLORED: &str = "Color the whole row";

/// The list as a part of two other screens.
pub const BELOW_LISTEN: &str = "DX spots below the waterfall";
pub const BELOW_LOG: &str = "DX spots below the logbook";

pub const OPTIONS: [(&str, &str); 4] = [
    (CLICK, TUNES),
    (SIZE, "Normal"),
    (CONTINENT, "All"),
    (HEARD_IN, "All"),
];
/// Texts that are kept.
pub const TEXTS: [&str; 5] = [COLUMNS, PHONE_COLUMNS, ORDER, LEFT_OUT, WANTS];

pub const CONTINENTS: [(&str, &str); 7] = [
    ("Europe", "EU"),
    ("Asia", "AS"),
    ("Africa", "AF"),
    ("North America", "NA"),
    ("South America", "SA"),
    ("Oceania", "OC"),
    ("Antarctica", "AN"),
];
const SIZES: [(&str, f32); 4] = [
    ("Small", 0.88),
    ("Normal", 1.0),
    ("Large", 1.2),
    ("Very large", 1.45),
];

pub const HELP: &[(&str, &str)] = &[
    (
        "Columns",
        "What stands in the list, and in which order. Drag the right edge of a column's name to make it wider, and press the name to sort by it. A third press shows the newest first again.",
    ),
    (
        "Worked marks",
        "Three marks for the country, the continent, a zone, the prefix or the grid of a station: E for ever, B for this band, M for this kind of mode. Filled means that it would be new, a frame that it was worked, faint that it is confirmed.",
    ),
    (
        LEFT_OUT,
        "Callsigns that are not shown, whether they are spotted or did the spotting. Separate them with commas. A star stands for anything.",
    ),
    (
        WANTS,
        "Only stations that would be new for your logbook in one of these: ever, on the band or in the kind of mode. Nothing chosen means all stations.",
    ),
    (CONTINENT, "Only stations on this continent."),
    (
        HEARD_IN,
        "Only spots from people and receivers on this continent. What is heard near you, you may hear too.",
    ),
    (
        NO_DOUBTFUL,
        "Leaves out stations that only automatic receivers heard and that look like a misread callsign. In the list they are faint and have a question mark.",
    ),
    (
        CLICK,
        "Whether one click on a spot tunes to it, or only shows who that is. In the second case two clicks tune.",
    ),
    (
        KEEP_MODE,
        "The receiver keeps its mode when you choose a spot. Otherwise it takes the one of the station.",
    ),
    (
        TURNS,
        "Turns the antenna to every station you choose, if the rotator is connected.",
    ),
    (
        SPLITS,
        "If a comment says that a station listens somewhere else, such as up 2, the connected transceiver sends there. The next station without that ends it.",
    ),
    (SIZE, "How large the letters of the list are."),
    (
        ZERO,
        "Shows the zero of callsigns as Ø, so that it is no O.",
    ),
    (STRIPES, "Every other row of the list is a little lighter."),
    (
        COLORED,
        "Colors whole rows by what the station would bring to your logbook, not only its callsign. The colors are those of the theme, named rare and wanted there.",
    ),
    (
        BELOW_LISTEN,
        "Shows the list of the DX spots screen also below the waterfall.",
    ),
    (
        BELOW_LOG,
        "Shows the list of the DX spots screen also below the logbook.",
    ),
];

/// What can be chosen for an option of the list.
pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    Some(match name {
        CLICK => vec![TUNES, LOOKS_UP],
        SIZE => SIZES.map(|s| s.0).to_vec(),
        CONTINENT | HEARD_IN => {
            let all = CONTINENTS.into_iter().map(|c| c.0);
            std::iter::once("All").chain(all).collect()
        }
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Column {
    Utc,
    Ago,
    Mhz,
    Band,
    Call,
    Mode,
    Country,
    Distance,
    Bearing,
    Latitude,
    Longitude,
    Qsx,
    Grid,
    State,
    CqZone,
    ItuZone,
    Continent,
    Prefix,
    Reference,
    Place,
    Comment,
    About,
    Level,
    By,
    ByGrid,
    ByCountry,
    Heard,
    Source,
    Log,
    Marks(Thing),
    Bands,
    Modes,
    Member(Member),
}

/// Name and usual width.
const ALL: [(Column, &str, f32); 44] = [
    (Column::Utc, "UTC", 48.0),
    (Column::Ago, "Ago", 48.0),
    (Column::Mhz, "MHz", 74.0),
    (Column::Band, "Band", 50.0),
    (Column::Call, "Callsign", 96.0),
    (Column::Mode, "Mode", 44.0),
    (Column::Country, "Country", 150.0),
    (Column::Distance, "Distance", 68.0),
    (Column::Bearing, "Bearing", 56.0),
    (Column::Latitude, "Latitude", 62.0),
    (Column::Longitude, "Longitude", 70.0),
    (Column::Qsx, "QSX", 74.0),
    (Column::Grid, "Grid", 62.0),
    (Column::State, "State", 50.0),
    (Column::CqZone, "CQ zone", 60.0),
    (Column::ItuZone, "ITU zone", 60.0),
    (Column::Continent, "Continent", 70.0),
    (Column::Prefix, "Prefix", 60.0),
    (Column::Reference, "Reference", 92.0),
    (Column::Place, "Place", 150.0),
    (Column::Comment, "Comment", 180.0),
    (Column::About, "About", 130.0),
    (Column::Level, "dB", 40.0),
    (Column::By, "Heard by", 88.0),
    (Column::ByGrid, "Heard in grid", 86.0),
    (Column::ByCountry, "Heard in country", 130.0),
    (Column::Heard, "Reports", 58.0),
    (Column::Source, "Source", 90.0),
    (Column::Log, "Logbook", 84.0),
    (Column::Marks(Thing::Country), "Worked country", 104.0),
    (Column::Marks(Thing::Continent), "Worked continent", 112.0),
    (Column::Marks(Thing::CqZone), "Worked CQ zone", 112.0),
    (Column::Marks(Thing::ItuZone), "Worked ITU zone", 112.0),
    (Column::Marks(Thing::Prefix), "Worked prefix", 104.0),
    (Column::Marks(Thing::Grid), "Worked grid", 96.0),
    (Column::Marks(Thing::State), "Worked state", 96.0),
    (Column::Marks(Thing::County), "Worked county", 104.0),
    (Column::Bands, "Bands worked", 150.0),
    (Column::Modes, "Modes worked", 110.0),
    (Column::Member(Member::Lotw), "LoTW", 50.0),
    (Column::Member(Member::Eqsl), "eQSL", 50.0),
    (Column::Member(Member::ClubLog), "Club Log", 62.0),
    (Column::Member(Member::Skcc), "SKCC", 50.0),
    (Column::Member(Member::Fists), "FISTS", 50.0),
];

/// What the list has at first. It fits beside the band map of a usual window.
const USUAL: [Column; 9] = [
    Column::Ago,
    Column::Mhz,
    Column::Call,
    Column::Mode,
    Column::About,
    Column::Distance,
    Column::Bearing,
    Column::By,
    Column::Log,
];
/// A phone has these in the second line. Frequency, callsign, age and logbook have their own place there.
const USUAL_ON_PHONE: [Column; 3] = [Column::Mode, Column::Band, Column::About];
const FIXED_ON_PHONE: [Column; 4] = [Column::Mhz, Column::Call, Column::Ago, Column::Log];

/// By what a phone can sort, where no head has the columns.
pub fn sortable() -> impl Iterator<Item = Column> {
    [
        Column::Ago,
        Column::Mhz,
        Column::Call,
        Column::Country,
        Column::Distance,
        Column::Log,
    ]
    .into_iter()
}

/// The widths a column can have.
const NARROW: f32 = 28.0;
const WIDE: f32 = 600.0;

impl Column {
    pub fn name(self) -> &'static str {
        ALL.iter().find(|c| c.0 == self).map_or("", |c| c.1)
    }

    fn usual(self) -> f32 {
        ALL.iter().find(|c| c.0 == self).map_or(80.0, |c| c.2)
    }

    pub fn named(name: &str) -> Option<Self> {
        let same = |c: &&(Column, &str, f32)| c.1.eq_ignore_ascii_case(name.trim());
        ALL.iter().find(same).map(|c| c.0)
    }

    /// The key of its explanation.
    pub fn help(self) -> &'static str {
        match self {
            Column::Marks(_) => "Worked marks",
            Column::Ago | Column::Log => "Spots",
            _ => "",
        }
    }

    /// Whether what stands there makes no sense without the name of the column.
    fn needs_name(self) -> bool {
        !matches!(
            self,
            Column::Utc
                | Column::Ago
                | Column::Mhz
                | Column::Band
                | Column::Call
                | Column::Mode
                | Column::Country
                | Column::Distance
                | Column::Bearing
                | Column::Grid
                | Column::Reference
                | Column::Place
                | Column::Comment
                | Column::About
                | Column::Level
                | Column::Source
                | Column::Log
        )
    }
}

/// A column and how wide it is.
pub type Shown = (Column, f32);

fn read_columns(text: &str, usual: &[Column]) -> Vec<Shown> {
    let mut all: Vec<Shown> = Vec::new();
    for part in text.split(',') {
        let part = part.trim();
        let (name, width) = match part.rsplit_once(' ') {
            Some((name, width)) => (name, width.parse::<f32>().ok()),
            None => (part, None),
        };
        // Without a width the whole of it is the name, such as in "Heard by".
        let name = if width.is_some() { name } else { part };
        let Some(column) = Column::named(name) else {
            continue;
        };
        let width = width.filter(|w| w.is_finite());
        let width = width.unwrap_or(column.usual()).clamp(NARROW, WIDE);
        if !all.iter().any(|c| c.0 == column) {
            all.push((column, width));
        }
    }
    match all.is_empty() {
        true => usual.iter().map(|c| (*c, c.usual())).collect(),
        false => all,
    }
}

fn write_columns(all: &[Shown]) -> String {
    let all = all.iter().map(|(c, w)| format!("{} {w:.0}", c.name()));
    all.collect::<Vec<_>>().join(", ")
}

/// A spot in the list with what is known about its station.
pub struct Row {
    pub spot: Spot,
    pub facts: Rc<Facts>,
    pub worked: Worked,
    pub way: Option<Way>,
    /// How far from home whoever heard it is, in km.
    pub near: Option<f64>,
}

/// What the rows were chosen with. They are only chosen again when something of it is another one.
#[derive(PartialEq)]
struct With {
    spots: u64,
    facts: u64,
    filters: [Filter; 2],
    worth: &'static str,
    aim: &'static str,
    order: String,
    /// Spots get too old also when nothing else happens.
    moment: u64,
}

/// The rows stay for so many seconds if nothing changes.
const STAY: f64 = 5.0;

#[derive(Default)]
pub struct List {
    rows: RefCell<Option<(With, Rc<Vec<Row>>)>>,
    /// The spot that was pressed last, as callsign and frequency.
    pub chosen: Option<(String, f64)>,
    /// The callsigns and frequencies on the map of the world as it was drawn last.
    pub on_map: Vec<(String, f64)>,
    /// The spot whose menu is open, and where.
    pub menu: Option<(Spot, Point<Pixels>)>,
    pub deeds: deeds::Deeds,
    pub own: filters::Own,
}

/// Puts what is not known behind everything else.
enum Rank {
    Number(f64),
    Text(String),
    Nothing,
}

impl Rank {
    fn compare(&self, other: &Self, down: bool) -> Ordering {
        let order = match (self, other) {
            (Rank::Number(a), Rank::Number(b)) => a.total_cmp(b),
            (Rank::Text(a), Rank::Text(b)) => a.cmp(b),
            (Rank::Nothing, Rank::Nothing) => return Ordering::Equal,
            (Rank::Nothing, _) => return Ordering::Greater,
            (_, Rank::Nothing) => return Ordering::Less,
            (Rank::Number(_), _) => Ordering::Less,
            (_, Rank::Number(_)) => Ordering::Greater,
        };
        if down { order.reverse() } else { order }
    }
}

/// How often the letters of a text fit into the usual ones, roughly.
fn length(text: &str) -> f32 {
    let wide = |c: char| match c {
        'i' | 'l' | 'j' | '.' | ',' | ':' | ' ' | '1' | '|' | '\'' => 4.6,
        'W' | 'M' | 'm' | 'w' => 12.0,
        c if c.is_uppercase() || c.is_ascii_digit() => 9.0,
        _ => 7.6,
    };
    text.chars().map(wide).sum()
}

/// What three marks say.
fn marks_words(marks: Option<[Status; 3]>) -> String {
    marks.map_or(String::new(), |m| {
        m.map(|s| words::t(s.label()).to_string()).join(" / ")
    })
}

impl Station {
    fn columns_key(&self) -> &'static str {
        if self.phone.on {
            PHONE_COLUMNS
        } else {
            COLUMNS
        }
    }

    /// The columns of the list on this device.
    pub fn spot_columns(&self) -> Vec<Shown> {
        let key = self.columns_key();
        let usual: &[Column] = match key {
            COLUMNS => &USUAL,
            _ => &USUAL_ON_PHONE,
        };
        read_columns(self.text(key), usual)
    }

    /// Those that could be added.
    pub fn other_columns(&self) -> Vec<Column> {
        let shown = self.spot_columns();
        let on_phone = self.phone.on;
        let all = ALL.iter().map(|c| c.0);
        all.filter(|c| !shown.iter().any(|s| s.0 == *c))
            .filter(|c| !on_phone || !FIXED_ON_PHONE.contains(c))
            .collect()
    }

    fn set_spot_columns(&mut self, all: &[Shown]) {
        let key = self.columns_key();
        self.texts.insert(key, write_columns(all));
        self.unsaved = true;
    }

    pub fn usual_columns(&mut self) {
        self.texts.insert(self.columns_key(), String::new());
        self.unsaved = true;
    }

    pub fn add_column(&mut self, column: Column) {
        let mut all = self.spot_columns();
        if !all.iter().any(|c| c.0 == column) {
            all.push((column, column.usual()));
            self.set_spot_columns(&all);
        }
    }

    /// The last one stays, because an empty list helps nobody.
    pub fn remove_column(&mut self, column: Column) {
        let mut all = self.spot_columns();
        all.retain(|c| c.0 != column);
        match all.is_empty() {
            true => self.say("One column has to stay"),
            false => self.set_spot_columns(&all),
        }
    }

    pub fn move_spot_column(&mut self, column: Column, back: bool) {
        let mut all = self.spot_columns();
        let Some(place) = all.iter().position(|c| c.0 == column) else {
            return;
        };
        match back {
            true => perfect_sdr_cluster::order::up(&mut all, place),
            false => perfect_sdr_cluster::order::down(&mut all, place),
        };
        self.set_spot_columns(&all);
    }

    pub fn set_column_width(&mut self, column: Column, width: f32) {
        let mut all = self.spot_columns();
        if let Some(found) = all.iter_mut().find(|c| c.0 == column) {
            found.1 = width.clamp(NARROW, WIDE);
            self.set_spot_columns(&all);
        }
    }

    /// The edge of a column was moved by so much since it was taken.
    pub fn drag_column(&mut self, column: Column, moved: Pixels, width: f32) {
        self.set_column_width(column, width + f32::from(moved) / self.column_scale());
    }

    /// How wide a column is on the screen for each of its units.
    pub fn column_scale(&self) -> f32 {
        wide(100.0) / 100.0 * self.spot_size()
    }

    /// Makes every column as wide as what stands in it.
    pub fn fit_columns(&mut self) {
        let (rows, now) = (self.spot_rows(), now());
        let mut all = self.spot_columns();
        for (column, width) in &mut all {
            let words = rows.iter().take(300).map(|row| {
                let text = self.spot_text(*column, row, now);
                match column {
                    Column::Marks(_) => 60.0,
                    _ => length(&text),
                }
            });
            let head = length(&words::t(column.name()));
            *width = (words.fold(head, f32::max) + 4.0).clamp(NARROW, 320.0);
        }
        self.set_spot_columns(&all);
    }

    // Sorting

    /// The column by which the list is sorted, and whether the other way round.
    pub fn spot_order(&self) -> (Column, bool) {
        let text = self.text(ORDER).trim();
        let (name, down) = match text.strip_suffix(" down") {
            Some(name) => (name, true),
            None => (text, false),
        };
        Column::named(name).map_or((Column::Ago, false), |c| (c, down))
    }

    /// The head of a column was pressed: by it, by it the other way round, and as at first.
    pub fn sort_spots_by(&mut self, column: Column) {
        let next = match self.spot_order() {
            (now, false) if now == column => format!("{} down", column.name()),
            (now, true) if now == column => String::new(),
            _ => column.name().into(),
        };
        self.texts.insert(ORDER, next);
        self.unsaved = true;
    }

    fn rank(&self, column: Column, row: &Row) -> Rank {
        let spot = &row.spot;
        let number = |n: Option<f64>| n.map_or(Rank::Nothing, Rank::Number);
        let zone = |z: u8| f64::from(z);
        match column {
            Column::Ago => Rank::Number(-spot.time),
            Column::Utc => Rank::Number(spot.time),
            Column::Mhz | Column::Band => Rank::Number(spot.frequency),
            Column::Qsx => number(spot.qsx),
            Column::Distance => number(row.way.map(|w| w.km)),
            Column::Bearing => number(row.way.map(|w| w.bearing)),
            Column::Latitude => number(self.spot_place(spot).map(|p| p.0.0)),
            Column::Longitude => number(self.spot_place(spot).map(|p| p.0.1)),
            Column::CqZone => number(row.facts.dx.as_ref().map(|d| zone(d.cq))),
            Column::ItuZone => number(row.facts.dx.as_ref().map(|d| zone(d.itu))),
            Column::Level => number(spot.level.map(f64::from)),
            Column::Heard => Rank::Number(f64::from(spot.spotters)),
            Column::Log => Rank::Number(f64::from(row.worked as u8)),
            Column::Marks(thing) => match self.worked_marks(spot, &row.facts, thing) {
                Some(marks) => Rank::Number(
                    marks
                        .into_iter()
                        .fold(0.0, |all, s| all * 3.0 + f64::from(s as u8)),
                ),
                None => Rank::Nothing,
            },
            _ => match self.column_words(column, row, 0.0) {
                text if text.is_empty() => Rank::Nothing,
                text => Rank::Text(text.to_uppercase()),
            },
        }
    }

    // What is shown

    /// What was chosen for the list beside the named filter, without what `spot_filter` has already.
    pub(super) fn list_filter(&self) -> Filter {
        let of = |name| {
            let chosen = self.option(name);
            let found = CONTINENTS.iter().find(|c| c.0 == chosen);
            found.map(|c| c.1.to_string()).into_iter().collect()
        };
        let left_out = self.text(LEFT_OUT).split([',', ';', ' ']);
        Filter {
            wants: Wants::read(self.text(WANTS)).0,
            continents: of(CONTINENT),
            by_continents: of(HEARD_IN),
            without: left_out
                .filter(|c| !c.is_empty())
                .map(str::to_uppercase)
                .collect(),
            no_doubtful: self.is_on(NO_DOUBTFUL),
            ..Filter::default()
        }
    }

    pub fn quick_wants(&self) -> Wants {
        Wants::read(self.text(WANTS)).0
    }

    pub fn set_quick_wants(&mut self, wants: Wants) {
        self.texts.insert(WANTS, wants.to_string());
        self.unsaved = true;
    }

    /// The spots that fit the filters in the order of the list. It is asked for with every picture, so the rows are
    /// kept until something changes.
    pub fn spot_rows(&self) -> Rc<Vec<Row>> {
        let now = now();
        let (facts, ..) = self.renew_facts();
        let with = With {
            spots: self.cluster.spots.version(),
            facts,
            filters: self.filters_now(),
            worth: self.option(super::WORTH),
            aim: self.spot_aim(),
            order: self.text(ORDER).into(),
            moment: (now / STAY) as u64,
        };
        let kept = &self.cluster.list.rows;
        if let Some((before, rows)) = kept.borrow().as_ref()
            && *before == with
        {
            return rows.clone();
        }
        let aim = self.spot_aim();
        let rows = self.shown_spots().into_iter().map(|s| self.row_of(s));
        let mut rows: Vec<Row> = rows.filter(|r| self.fits_aim(aim, r)).collect();
        // They come with the newest first.
        let (column, down) = self.spot_order();
        if (column, down) != (Column::Ago, false) {
            let ranked = rows.into_iter().map(|r| (self.rank(column, &r), r));
            let mut ranked: Vec<_> = ranked.collect();
            ranked.sort_by(|a, b| a.0.compare(&b.0, down));
            rows = ranked.into_iter().map(|r| r.1).collect();
        } else if self.nearest_first() {
            // What was heard near home may be heard there too. Of two that are equally near the newer one stays first.
            let far = |r: &Row| r.near.unwrap_or(f64::MAX);
            rows.sort_by(|a, b| far(a).total_cmp(&far(b)));
        }
        let rows = Rc::new(rows);
        *kept.borrow_mut() = Some((with, rows.clone()));
        rows
    }

    /// A spot with what is known about its station.
    pub fn row_of(&self, spot: &Spot) -> Row {
        Row {
            facts: self.facts(spot),
            worked: self.worked(spot),
            way: self.way_to_spot(spot),
            near: self.listener_km(spot),
            spot: spot.clone(),
        }
    }

    /// The spot that was pressed last, if it is still there.
    pub fn chosen_spot(&self) -> Option<&Spot> {
        let (call, hz) = self.cluster.list.chosen.as_ref()?;
        self.cluster.spots.get(call, *hz)
    }

    pub fn choose_spot(&mut self, spot: &Spot) {
        self.cluster.list.chosen = Some((spot.call.clone(), spot.frequency));
    }

    /// A callsign as it was chosen to be written.
    pub fn zeros(&self, call: &str) -> String {
        match self.is_on(ZERO) {
            true => call.replace('0', "Ø"),
            false => call.into(),
        }
    }

    /// How large the letters of the list are beside the usual ones.
    pub fn spot_size(&self) -> f32 {
        let chosen = self.option(SIZE);
        SIZES.iter().find(|s| s.0 == chosen).map_or(1.0, |s| s.1)
    }

    /// What stands in a column, in the language of the app. What people wrote stays as it is.
    pub fn spot_text(&self, column: Column, row: &Row, now: f64) -> String {
        let text = self.column_words(column, row, now);
        match column {
            Column::Ago
            | Column::Log
            | Column::Source
            | Column::About
            | Column::Distance
            | Column::Member(_) => words::t(text).to_string(),
            _ => text,
        }
    }

    fn column_words(&self, column: Column, row: &Row, now: f64) -> String {
        let (spot, dx) = (&row.spot, row.facts.dx.as_ref());
        let clock = || clock_at(spot.time)[..5].to_string();
        let place = || self.spot_place(spot).map(|p| p.0);
        let degrees = |d: Option<f64>| d.map_or(String::new(), |d| format!("{d:.1}°"));
        match column {
            Column::Utc => clock(),
            Column::Ago => super::age(now - spot.time),
            Column::Mhz => mhz(spot.frequency),
            Column::Band => spot.band_name().into(),
            Column::Call => {
                let doubt = if spot.doubtful { " ?" } else { "" };
                format!("{}{doubt}", self.zeros(&spot.call))
            }
            Column::Mode => spot.mode.clone(),
            Column::Country => dx.map_or(String::new(), |d| {
                format!("{} ({})", words::t(d.country.clone()), d.prefix)
            }),
            Column::Distance => {
                let km = row.facts.distance_km;
                km.map_or(String::new(), crate::units::exactly)
            }
            Column::Bearing => row
                .way
                .map_or(String::new(), |w| format!("{:.0}°", w.bearing)),
            Column::Latitude => degrees(place().map(|p| p.0)),
            Column::Longitude => degrees(place().map(|p| p.1)),
            Column::Qsx => spot.qsx.map_or(String::new(), mhz),
            Column::Grid => spot.grid.clone(),
            Column::State => row.facts.state.clone(),
            Column::CqZone => dx.map_or(String::new(), |d| d.cq.to_string()),
            Column::ItuZone => dx.map_or(String::new(), |d| d.itu.to_string()),
            Column::Continent => dx.map_or(String::new(), |d| d.continent.clone()),
            Column::Prefix => row.facts.wpx.clone(),
            Column::Reference => {
                let reference = spot.reference.as_ref();
                reference.map_or(String::new(), |r| r.1.clone())
            }
            Column::Place => spot.place.clone(),
            Column::Comment => spot.comment.clone(),
            Column::About => self.about_spot(spot),
            Column::Level => spot.level.map_or(String::new(), |l| l.to_string()),
            Column::By => self.zeros(&spot.spotter),
            Column::ByGrid => spot.spotter_grid.clone(),
            Column::ByCountry => {
                let by = row.facts.by.as_ref();
                by.map_or(String::new(), |b| words::t(b.country.clone()).to_string())
            }
            Column::Heard => spot.spotters.max(1).to_string(),
            Column::Source => spot.source.label().into(),
            Column::Log => row.worked.label().into(),
            Column::Marks(thing) => marks_words(self.worked_marks(spot, &row.facts, thing)),
            Column::Bands => self.bands_worked(spot).join(" "),
            Column::Modes => self.modes_worked(spot).join(" "),
            Column::Member(member) => match self.is_member(&row.facts, member) {
                Some(true) => "Yes".into(),
                _ => String::new(),
            },
        }
    }

    /// The second line of a spot on a phone.
    pub fn spot_line(&self, row: &Row, now: f64) -> String {
        let shown = self.spot_columns();
        let parts = shown.into_iter().filter_map(|(column, _)| {
            let text = self.spot_text(column, row, now);
            match text.is_empty() {
                true => None,
                false if column.needs_name() => Some(format!("{} {text}", words::t(column.name()))),
                false => Some(text),
            }
        });
        parts.collect::<Vec<_>>().join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_come_back_as_they_were() {
        let usual = read_columns("", &USUAL);
        assert_eq!(usual.len(), USUAL.len());
        assert_eq!(read_columns(&write_columns(&usual), &[]), usual);
        // What is not known, twice there or no width is left out.
        let read = read_columns(
            "Heard by, nonsense 40, MHz 9000, MHz 50, Ago x, UTC nan",
            &[],
        );
        assert_eq!(
            read,
            [(Column::By, 88.0), (Column::Mhz, WIDE), (Column::Utc, 48.0)]
        );
    }

    #[test]
    fn every_column_has_a_name_of_its_own() {
        for (column, name, _) in ALL {
            assert_eq!(Column::named(name), Some(column), "{name}");
            // It would be taken for a width or a direction.
            assert!(!name.contains(',') && !name.ends_with(" down"));
            let last = name.rsplit(' ').next().unwrap();
            assert!(last.parse::<f32>().is_err(), "{name}");
        }
    }

    #[test]
    fn what_is_not_known_is_always_the_last() {
        let all = || vec![Rank::Nothing, Rank::Number(2.0), Rank::Number(1.0)];
        for down in [false, true] {
            let mut ranks = all();
            ranks.sort_by(|a, b| a.compare(b, down));
            assert!(matches!(ranks[2], Rank::Nothing));
            let first = if down { 2.0 } else { 1.0 };
            assert!(matches!(ranks[0], Rank::Number(n) if n == first));
        }
    }
}
