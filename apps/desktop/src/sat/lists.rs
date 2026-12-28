// SPDX-License-Identifier: MPL-2.0

//! What is known of each satellite, and what people have changed in it: frequencies, tones, groups, links.
//!
//! All of that is in the line `set.Satellite NUMBER` of the settings, which also makes a satellite a favorite, see
//! [`crate::catalog`]. `own` says that a person has changed the frequencies, `before` has those of the database, `made`
//! says that the whole satellite was added by hand, `links` are the own ones, and `favorite` is there if the line alone
//! would not say it right. A group is a line `set.Satellite group ID` with its name and the numbers in it. Older versions
//! read the first kind and leave the second alone.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use serde_json::{Value, json};

use super::{Part, View};
use crate::catalog::{
    Entry, KEY, OUT, Only, channels_of, find, line_of, line_of_channel, satellite,
};
use crate::orbit::{BUILT_IN, Channel, MOON, SATELLITES, SUN};
use crate::station::{Screen, Station, now};
use crate::themes::keep;

pub const FIND: &str = "Find in the satellite data";
pub const NAME: &str = "Frequency name";
pub const DOWN: &str = "Down, MHz";
pub const UP: &str = "Up, MHz";
pub const WIDTH: &str = "Width, kHz";
pub const TONE: &str = "CTCSS tone, Hz";
pub const ARM: &str = "Arming tone, Hz";
pub const COMMENT: &str = "Frequency comment";
pub const NUMBER: &str = "New catalog number";
pub const CALLED: &str = "New satellite name";
pub const GROUP: &str = "New group of satellites";
pub const LINK: &str = "Link address";
pub const LINK_NAME: &str = "Link name";

/// The option that limits lists, maps and passes.
pub const SHOWN: &str = "Satellites shown";
const USUAL: [&str; 3] = ["All", "Amateur", "Weather"];

const GROUP_KEY: &str = "Satellite group ";
/// These marks in a line say that it does not make the satellite a favorite, or that its list decides. A quotation mark
/// inside of a text has a backslash before it, so no text can look like them.
pub const NO_FAVORITE: &str = "\"favorite\":false";
pub const BY_GROUP: &str = "\"favorite\":\"group\"";

/// More favorites than this would load orbits all day and make the map unreadable.
pub const MOST: usize = 250;

/// How one can receive, and how one can send. The first are the usual ones.
pub const MODES: [&str; 11] = [
    "NFM", "USB", "LSB", "CW", "AM", "WFM", "BPSK", "GFSK", "SSTV", "APT", "LRPT",
];
pub const SEND_MODES: [&str; 5] = ["NFM", "USB", "LSB", "CW", "AM"];

pub const PART: Part = Part {
    help: &[
        (
            "Satellite frequencies",
            "What a satellite sends on and where one sends to it. Press one to change it. Your values take the place of those of the database everywhere in the app, stay after an update of the list, and can be taken back.",
        ),
        (
            "Kind of frequency",
            "Beacon: the satellite only sends. Repeater: one sends on one frequency and is heard on another one. Transponder: the same with a whole range of frequencies.",
        ),
        (
            "Inverting",
            "Most transponders turn the band around: who sends higher is heard lower, and LSB becomes USB.",
        ),
        (
            TONE,
            "A tone below the voice, without which many FM repeaters stay silent. SO-50, AO-91 and the ISS want 67 Hz.",
        ),
        (
            ARM,
            "Some repeaters are switched on by another tone first. SO-50 wants 74.4 Hz for two seconds and then stays on for ten minutes.",
        ),
        (
            "Groups of satellites",
            "Own lists, such as those for one antenna. \"Satellites shown\" limits the list, the map and the passes to one of them. A satellite can be in several groups and needs not to be a favorite.",
        ),
        (
            "Satellite links",
            "Pages on the internet about this satellite. They open in the browser.",
        ),
        (
            "Working amateur satellites",
            "Makes every satellite a favorite that sends in the amateur service at the moment, as far as the database of SatNOGS knows. Your other favorites stay.",
        ),
        (
            "Satellite table",
            "A press on the name of a column sorts by it, another one turns the order around. The age is that of the orbit: after two weeks it is not exact any more.",
        ),
        (
            NUMBER,
            "The number of the satellite in the NORAD catalog, such as 25544 for the ISS. Its orbit is loaded by this number.",
        ),
    ],
    options: &[],
    switches: &[],
    texts: &[
        (FIND, ""),
        (NAME, ""),
        (DOWN, ""),
        (UP, ""),
        (WIDTH, ""),
        (TONE, ""),
        (ARM, ""),
        (COMMENT, ""),
        (NUMBER, ""),
        (CALLED, ""),
        (GROUP, ""),
        (LINK, ""),
        (LINK_NAME, ""),
    ],
    typed: &[
        FIND, NAME, DOWN, UP, WIDTH, TONE, ARM, COMMENT, NUMBER, CALLED, GROUP, LINK, LINK_NAME,
    ],
    entries: |name| (name == SHOWN).then(shown_choices),
    settings: Vec::new,
    functions: &[
        (
            "Edit the frequencies of this satellite",
            "Satellites",
            "Satellite frequencies",
            Station::edit_frequencies,
        ),
        (
            "Add a frequency to this satellite",
            "Satellites",
            "Satellite frequencies",
            |s| {
                s.edit_frequencies();
                s.new_sat_channel();
            },
        ),
        (
            "Add a satellite by hand",
            "Satellites",
            NUMBER,
            Station::begin_by_hand,
        ),
        (
            "Groups of satellites",
            "Satellites",
            "Groups of satellites",
            |s| {
                s.edit_frequencies();
                s.edit(GROUP);
            },
        ),
        (
            "All working amateur satellites as favorites",
            "Satellites",
            "Working amateur satellites",
            Station::star_working,
        ),
        (
            "Undo the last change of the satellites",
            "Satellites",
            "",
            Station::undo_satellites,
        ),
    ],
    follow: |s, _| s.follow_lists(),
};

thread_local! {
    /// The names of the groups, for the option [`SHOWN`].
    static GROUPS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

fn shown_choices() -> Vec<&'static str> {
    let groups = GROUPS.with_borrow(Clone::clone);
    USUAL.into_iter().chain(groups).collect()
}

/// The fields of the form, in the order they are typed.
const FORM: [&str; 7] = [NAME, DOWN, UP, WIDTH, TONE, ARM, COMMENT];

/// Whether Enter and Tab do something of their own in this text.
pub fn is_field(name: &str) -> bool {
    name != FIND && PART.typed.contains(&name)
}

/// Whether a line of the settings is about a group.
pub fn is_group(name: &str) -> bool {
    name.starts_with(GROUP_KEY)
}

/// Satellites that somebody has put together.
#[derive(Clone, PartialEq, Debug)]
pub struct Group {
    pub id: String,
    pub name: &'static str,
    pub numbers: Vec<u64>,
}

impl Group {
    fn read(id: &str, line: &str) -> Option<Self> {
        let line: Value = serde_json::from_str(line).ok()?;
        let name = line["name"].as_str()?.trim();
        let numbers = line["satellites"].as_array()?.iter();
        (!name.is_empty()).then(|| Self {
            id: id.into(),
            name: keep(name),
            numbers: numbers.filter_map(Value::as_u64).collect(),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    #[default]
    Beacon,
    Repeater,
    Transponder,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Beacon, Kind::Repeater, Kind::Transponder];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Beacon => "Beacon",
            Kind::Repeater => "Repeater",
            Kind::Transponder => "Transponder",
        }
    }

    pub fn of(channel: &Channel) -> Self {
        match channel.width > 0.0 {
            true => Kind::Transponder,
            false if channel.sends() => Kind::Repeater,
            false => Kind::Beacon,
        }
    }
}

/// The frequency that is being changed or added. What is typed is in the texts.
#[derive(Clone, PartialEq, Debug)]
pub struct Form {
    pub satellite: usize,
    /// Its place in the list, or nothing for a new one.
    pub channel: Option<usize>,
    pub kind: Kind,
    pub straight: bool,
    pub mode: &'static str,
    pub send_mode: &'static str,
}

/// Which satellites the table shows.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Scope {
    #[default]
    Favorites,
    All,
    /// The id of a group.
    Group(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Column {
    Favorite,
    #[default]
    Name,
    Number,
    Frequencies,
    State,
    Age,
    Source,
    Groups,
    Links,
}

impl Column {
    pub const ALL: [Column; 9] = [
        Column::Favorite,
        Column::Name,
        Column::Number,
        Column::Frequencies,
        Column::State,
        Column::Age,
        Column::Source,
        Column::Groups,
        Column::Links,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Column::Favorite => "Favorite",
            Column::Name => "Name",
            Column::Number => "Number",
            Column::Frequencies => "Frequencies",
            Column::State => "State",
            Column::Age => "Age of orbit",
            Column::Source => "Source",
            Column::Groups => "Groups",
            Column::Links => "Links",
        }
    }
}

/// One line of the table.
#[derive(Clone)]
pub struct Row {
    pub entry: Arc<Entry>,
    pub favorite: bool,
    pub state: &'static str,
    /// Seconds since the date of the orbit.
    pub age: Option<f64>,
    pub source: String,
    pub groups: String,
    pub links: usize,
}

impl Row {
    pub fn number(&self) -> u64 {
        self.entry.number
    }

    /// How many frequencies there are, and in which bands.
    pub fn frequencies(&self) -> String {
        match self.entry.frequencies() {
            0 => "None".into(),
            n => format!("{n}, {}", self.entry.bands()),
        }
    }
}

/// How old something is, for a table.
pub fn age_words(seconds: Option<f64>) -> String {
    let Some(seconds) = seconds else {
        return "None yet".into();
    };
    match seconds.max(0.0) / 3600.0 {
        h if h < 1.0 => "New".into(),
        h if h < 48.0 => format!("{h:.0} h"),
        h => format!("{:.0} days", h / 24.0),
    }
}

/// A page on the internet.
#[derive(Clone, PartialEq, Debug)]
pub struct Link {
    pub name: String,
    pub address: String,
    /// The place among the own ones, if somebody has added it.
    pub own: Option<usize>,
}

/// An address as a browser wants it, if it is one of a page.
fn address(text: &str) -> Option<String> {
    let text = text.trim();
    let whole = match text.contains("://") {
        true => text.to_string(),
        false => format!("https://{text}"),
    };
    let rest = whole
        .strip_prefix("https://")
        .or(whole.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?;
    let fine = host.contains('.') && !whole.chars().any(|c| c.is_whitespace() || c.is_control());
    fine.then_some(whole)
}

/// A number as people type it. Nothing is 0.
fn number(text: &str) -> Option<f64> {
    match text.trim() {
        "" => Some(0.0),
        text => text
            .replace(',', ".")
            .parse()
            .ok()
            .filter(|n: &f64| n.is_finite()),
    }
}

/// A frequency in MHz with at least three digits behind the point.
pub fn mhz_text(mhz: f64) -> String {
    let text = format!("{mhz:.6}");
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let part = part.trim_end_matches('0');
    format!("{whole}.{part:0<3}")
}

/// Such as "67" or "74.4", and nothing for 0.
fn plain_number(value: f64) -> String {
    match value {
        0.0 => String::new(),
        v => v.to_string(),
    }
}

/// The lines of the settings about satellites, as they were before something was changed.
type Lines = BTreeMap<String, String>;

/// What the table was made of: a count of the changes, the second, what is typed and chosen.
type Asked = (u64, u64, Scope, String, Only, (Column, bool));

#[derive(Default)]
pub struct Lists {
    pub groups: Vec<Group>,
    /// What the database says about a satellite, for those that the app knows.
    first: HashMap<u64, Value>,
    /// Those with own frequencies, for the list of all satellites.
    changed: HashMap<u64, Arc<Entry>>,
    pub form: Option<Form>,
    /// What was done last, and how the lines were before.
    undo: Option<(&'static str, Lines)>,
    pub scope: Scope,
    pub only: Only,
    /// The column, and whether the order is turned around.
    pub sort: (Column, bool),
    /// On a narrow screen: one satellite instead of the table.
    pub open: bool,
    /// A satellite is being added by hand.
    pub by_hand: bool,
    /// The id of the group that gets another name.
    pub renames: Option<String>,
    /// All working satellites become favorites as soon as the list is there.
    awaits: bool,
    /// Counts the changes.
    changes: u64,
    table: RefCell<Option<(Asked, Rc<Vec<Row>>)>>,
}

impl Lists {
    pub fn changed(&self) -> &HashMap<u64, Arc<Entry>> {
        &self.changed
    }

    /// Notes what the database says about a satellite.
    pub fn came_as(&mut self, number: u64, line: Value) {
        self.first.insert(number, line);
    }

    pub fn group(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    /// What can be undone.
    pub fn can_undo(&self) -> Option<&'static str> {
        self.undo.as_ref().map(|u| u.0)
    }
}

fn key_of(number: u64) -> String {
    format!("{KEY}{number}")
}

fn is_changed(line: &Value) -> bool {
    line["own"] == true || line["made"] == true
}

impl Station {
    /// Makes the satellites and groups known that the settings name.
    pub fn learn_satellites(&mut self) {
        let numbers = self.config.set.keys();
        let numbers: Vec<u64> = numbers
            .filter_map(|n| n.strip_prefix(KEY)?.parse().ok())
            .collect();
        for number in numbers {
            self.learn_line(number);
        }
        for (index, satellite) in SATELLITES.iter().enumerate() {
            if !self.config.set.contains_key(&key_of(satellite.number)) {
                self.as_it_came(index);
            }
        }
        self.learn_groups();
        self.sky.grow();
    }

    /// The same after one line was changed.
    pub fn learn_satellite(&mut self, name: &str) {
        match name.strip_prefix(KEY).map(str::parse) {
            Some(Ok(number)) => self.learn_line(number),
            _ => self.learn_groups(),
        }
        self.sky.grow();
    }

    fn satellite_line(&self, number: u64) -> Option<Value> {
        let line: Value = serde_json::from_str(self.config.set.get(&key_of(number))?).ok()?;
        line.is_object().then_some(line)
    }

    fn learn_line(&mut self, number: u64) {
        self.sat.lists.changes += 1;
        self.sat.lists.changed.remove(&number);
        let place = SATELLITES.place(number);
        let Some(line) = self.satellite_line(number) else {
            if let Some(index) = place {
                self.as_it_came(index);
            }
            return;
        };
        let changed = is_changed(&line);
        if line["before"].is_array() {
            let first = json!({
                "name": line["name"], "weather": line["weather"], "channels": line["before"],
            });
            self.sat.lists.came_as(number, first);
        } else if !changed {
            self.sat.lists.came_as(number, line.clone());
        }
        match place {
            None => match satellite(number, &line.to_string()) {
                Some(satellite) => SATELLITES.learn(satellite),
                None => return,
            },
            Some(index) if changed || SATELLITES[index].added => {
                if let Some(channels) = channels_of(&line) {
                    SATELLITES.change(index, line["name"].as_str(), channels);
                }
            }
            // The app knows it better than an old line does.
            Some(index) => self.as_it_came(index),
        }
        if changed {
            let entry = match self.catalog.entry(number) {
                Some(entry) => entry.changed(line),
                None => {
                    let name = SATELLITES.place(number).map_or("", |i| SATELLITES[i].name);
                    Entry::new(number, name.into(), String::new(), line, None)
                }
            };
            self.sat.lists.changed.insert(number, Arc::new(entry));
        }
    }

    /// Gives a satellite the frequencies that came with the app or from the database.
    fn as_it_came(&mut self, index: usize) {
        if let Some(channels) = self.first_channels(index) {
            SATELLITES.change(index, None, channels);
        }
    }

    fn first_channels(&self, index: usize) -> Option<Vec<Channel>> {
        let number = SATELLITES[index].number;
        match BUILT_IN.iter().find(|s| s.number == number) {
            Some(first) => Some(first.channels.to_vec()),
            None => channels_of(self.sat.lists.first.get(&number)?),
        }
    }

    fn learn_groups(&mut self) {
        let set = self.config.set.iter();
        let mut groups: Vec<Group> = set
            .filter_map(|(name, line)| Group::read(name.strip_prefix(GROUP_KEY)?, line))
            .collect();
        groups.sort_by_key(|g| g.name.to_lowercase());
        GROUPS.with_borrow_mut(|names| *names = groups.iter().map(|g| g.name).collect());
        self.sat.lists.groups = groups;
        self.sat.lists.changes += 1;
        if let Scope::Group(id) = &self.sat.lists.scope
            && self.sat.lists.group(id).is_none()
        {
            self.sat.lists.scope = Scope::Favorites;
        }
        if !shown_choices().contains(&self.option(SHOWN)) {
            self.set_option(SHOWN, USUAL[0]);
        }
        self.know_members();
    }

    /// Satellites of the groups that the app does not know yet, once the list of all is there.
    fn know_members(&mut self) {
        let groups = self.sat.lists.groups.iter();
        let missing = groups
            .flat_map(|g| &g.numbers)
            .filter(|n| SATELLITES.place(**n).is_none());
        let missing: Vec<_> = missing
            .filter_map(|n| self.catalog.entry(*n).cloned())
            .collect();
        for entry in missing {
            self.known(&entry);
        }
    }

    /// The list of all satellites was loaded.
    pub fn catalog_came(&mut self) {
        let numbers: Vec<u64> = self.sat.lists.changed.keys().copied().collect();
        for number in numbers {
            self.learn_line(number);
        }
        self.know_members();
        self.sat.lists.changes += 1;
    }

    fn follow_lists(&mut self) {
        let shown = self.screen == Screen::Satellites && self.sat.view == View::Details;
        if shown || self.sat.lists.awaits {
            self.load_catalog();
        }
        if self.sat.lists.awaits && !self.catalog.is_loading() {
            self.sat.lists.awaits = false;
            match self.catalog.is_empty() {
                true => self.say("The list of all satellites could not be loaded"),
                false => self.star_working(),
            }
        }
    }

    // Lines of the settings

    /// What the settings say about a satellite, or would say.
    fn satellite_line_now(&self, index: usize) -> Value {
        let satellite = &SATELLITES[index];
        let now = line_of(satellite);
        let kept = self.config.set.get(&key_of(satellite.number));
        let mut line = self
            .satellite_line(satellite.number)
            .unwrap_or_else(|| now.clone());
        line["channels"] = now["channels"].clone();
        if line["favorite"].is_null() {
            line["favorite"] = match kept {
                Some(text) => json!(text != OUT),
                None if satellite.added => json!(false),
                None => json!("group"),
            };
        }
        line
    }

    /// Writes the line of a satellite as short as it can be.
    fn put_satellite_line(&mut self, number: u64, mut line: Value) {
        let added = SATELLITES.place(number).is_none_or(|i| SATELLITES[i].added);
        let mut groups = self.sat.lists.groups.iter();
        let linked = line["links"].as_array().is_some_and(|l| !l.is_empty());
        // The app has to know the frequencies of a member also without the internet.
        let member = added && groups.any(|g| g.numbers.contains(&number));
        let whole = is_changed(&line) || linked || member;
        let text = match &line["favorite"] {
            _ if whole => Some(line.to_string()),
            Value::String(_) => None,
            Value::Bool(false) => (!added).then(|| OUT.to_string()),
            _ => {
                if let Some(line) = line.as_object_mut() {
                    line.retain(|k, _| ["name", "weather", "channels"].contains(&k.as_str()));
                }
                Some(line.to_string())
            }
        };
        match text {
            Some(text) => _ = self.config.set.insert(key_of(number), text),
            None => _ = self.config.set.remove(&key_of(number)),
        }
        self.unsaved = true;
        self.learn_line(number);
        self.sky.grow();
    }

    /// Notes the lines before something is changed that somebody may want back.
    fn remember_satellites(&mut self, what: &'static str) {
        self.sat.lists.undo = Some((what, self.satellite_lines()));
    }

    fn satellite_lines(&self) -> Lines {
        let lines = self.config.set.iter();
        let lines = lines.filter(|(name, _)| Self::is_satellite_line(name));
        lines.map(|(n, l)| (n.clone(), l.clone())).collect()
    }

    /// Takes back the last change of the favorites, frequencies, groups or links.
    pub fn undo_satellites(&mut self) {
        let Some((_, before)) = self.sat.lists.undo.take() else {
            return self.say("There is nothing to undo");
        };
        let now = self.satellite_lines();
        for name in now.keys().filter(|n| !before.contains_key(*n)) {
            self.config.set.remove(name);
        }
        let other: Vec<String> = now
            .keys()
            .chain(before.keys())
            .filter(|n| now.get(*n) != before.get(*n))
            .cloned()
            .collect();
        self.config.set.extend(before);
        for name in other {
            self.learn_satellite(&name);
        }
        self.sat.lists.form = None;
        self.unsaved = true;
        self.say("It is as it was before");
    }

    // Favorites

    /// Makes a satellite a favorite or not. What was changed in it stays.
    pub fn set_favorite(&mut self, index: usize, on: bool) {
        if self.has_satellite(index) == on {
            return;
        }
        let satellite = &SATELLITES[index];
        let mut line = self.satellite_line_now(index);
        // Its list says the same by itself.
        let same = !satellite.added && self.is_on(satellite.list) == on;
        line["favorite"] = if same { json!("group") } else { json!(on) };
        self.put_satellite_line(satellite.number, line);
    }

    /// Makes all satellites in the table favorites, or none of them.
    pub fn star_rows(&mut self, on: bool) {
        let rows = self.data_rows();
        let entries = rows.iter().filter(|r| r.favorite != on);
        let entries: Vec<_> = entries.map(|r| r.entry.clone()).collect();
        self.star_many(entries, on);
    }

    /// Makes every satellite a favorite that works and is there for radio amateurs.
    pub fn star_working(&mut self) {
        if self.catalog.is_empty() {
            self.sat.lists.awaits = true;
            self.load_catalog();
            return self.say("Loading the list of all satellites");
        }
        let all = self.all_satellites("", Only::Working).into_iter();
        let new = all.filter(|e| !self.is_favorite(e.number)).collect();
        self.star_many(new, true);
    }

    fn star_many(&mut self, entries: Vec<Arc<Entry>>, on: bool) {
        let count = entries.len();
        if count == 0 {
            return self.say(match on {
                true => "They are favorites already",
                false => "None of them is a favorite",
            });
        }
        let have = (0..SATELLITES.len())
            .filter(|i| self.has_satellite(*i))
            .count();
        if on && have + count > MOST {
            return self.say(format!(
                "That would be {} favorites, and {MOST} are the most. Look for some of them first",
                have + count
            ));
        }
        self.remember_satellites("Favorites");
        for entry in entries {
            // Its orbit came with the list, so nothing is loaded here.
            if let Some(index) = self.known(&entry) {
                self.set_favorite(index, on);
            }
        }
        self.say(match on {
            true => format!("{count} more favorites"),
            false => format!("{count} favorites less"),
        });
    }

    /// Whether a satellite belongs to those that are shown, apart from being a favorite.
    pub fn fits_shown(&self, index: usize) -> bool {
        let satellite = &SATELLITES[index];
        match self.option(SHOWN) {
            "" | "All" => true,
            "Amateur" => !satellite.weather(),
            "Weather" => satellite.weather(),
            name => {
                let group = self.sat.lists.groups.iter().find(|g| g.name == name);
                group.is_some_and(|g| g.numbers.contains(&satellite.number))
            }
        }
    }

    /// Whether lists, maps and tables show a satellite: the favorites, or exactly those of the chosen group.
    pub fn shows_satellite(&self, index: usize) -> bool {
        let all = USUAL.contains(&self.option(SHOWN)) || self.option(SHOWN).is_empty();
        self.fits_shown(index) && (!all || self.has_satellite(index))
    }

    // Frequencies

    /// Opens what is known of the followed satellite, where it can be changed.
    pub fn edit_frequencies(&mut self) {
        self.show_sat(View::Details);
        self.sat.lists.open = true;
    }

    /// The form, if it is about the followed satellite.
    pub fn channel_form(&self) -> Option<&Form> {
        let form = self.sat.lists.form.as_ref();
        form.filter(|f| f.satellite == self.tracked)
    }

    fn fill_channel_form(&mut self, texts: [(&'static str, String); 7]) {
        self.texts.extend(texts);
    }

    /// Opens an empty form.
    pub fn new_sat_channel(&mut self) {
        self.fill_channel_form(FORM.map(|n| (n, String::new())));
        self.sat.lists.form = Some(Form {
            satellite: self.tracked,
            channel: None,
            kind: Kind::Repeater,
            straight: false,
            mode: MODES[0],
            send_mode: "",
        });
    }

    /// Puts a frequency into the form.
    pub fn open_channel(&mut self, channel: usize) {
        let Some(c) = SATELLITES[self.tracked].channels.get(channel) else {
            return;
        };
        self.fill_channel_form([
            (NAME, c.name.to_string()),
            (DOWN, mhz_text(c.down)),
            (
                UP,
                if c.sends() {
                    c.up.into()
                } else {
                    String::new()
                },
            ),
            (WIDTH, plain_number(c.width)),
            (TONE, plain_number(c.tone)),
            (ARM, plain_number(c.arm)),
            (COMMENT, c.comment.to_string()),
        ]);
        self.sat.lists.form = Some(Form {
            satellite: self.tracked,
            channel: Some(channel),
            kind: Kind::of(c),
            straight: c.straight,
            mode: c.mode,
            send_mode: c.send_mode,
        });
    }

    /// What is typed, if it makes sense.
    fn typed_channel(&self, form: &Form) -> Result<Channel, String> {
        let read = |name: &str| {
            let text = self.text(name);
            number(text).ok_or(format!("{name}: \"{}\" is not a number", text.trim()))
        };
        let range = 0.01..1e6;
        let down = read(DOWN)?;
        if !range.contains(&down) {
            return Err("Type the frequency on which the satellite sends, such as 145.96".into());
        }
        let up = match form.kind {
            Kind::Beacon => 0.0,
            _ => read(UP)?,
        };
        if form.kind != Kind::Beacon && !range.contains(&up) {
            return Err("Type the frequency on which you send, such as 435.25".into());
        }
        let width = match form.kind {
            Kind::Transponder => read(WIDTH)?,
            _ => 0.0,
        };
        if form.kind == Kind::Transponder && !(0.1..=1e5).contains(&width) {
            return Err("Type how wide the transponder is, in kHz".into());
        }
        let tone = |name: &str| match form.kind {
            Kind::Repeater => read(name),
            _ => Ok(0.0),
        };
        let (tone, arm) = (tone(TONE)?, tone(ARM)?);
        if [tone, arm]
            .iter()
            .any(|t| *t != 0.0 && !(60.0..=260.0).contains(t))
        {
            return Err("CTCSS tones are between 60 and 260 Hz".into());
        }
        let named = match self.text(NAME).trim() {
            "" => form.kind.label(),
            name => keep(name),
        };
        Ok(Channel {
            name: named,
            down,
            width,
            up: match up {
                0.0 => "None",
                up => keep(&mhz_text(up)),
            },
            mode: form.mode,
            straight: form.kind == Kind::Transponder && form.straight,
            send_mode: match form.kind {
                Kind::Beacon => "",
                _ => form.send_mode,
            },
            tone,
            arm,
            comment: keep(self.text(COMMENT).trim()),
        })
    }

    /// Writes the frequencies of a satellite into the settings, from where they are used everywhere at once.
    fn put_channels(&mut self, index: usize, what: &'static str, channels: &[Channel]) {
        self.remember_satellites(what);
        let satellite = &SATELLITES[index];
        let mut line = self.satellite_line_now(index);
        if satellite.added && !is_changed(&line) {
            line["before"] = line["channels"].take();
        }
        line["own"] = true.into();
        line["channels"] = channels.iter().map(line_of_channel).collect();
        self.put_satellite_line(satellite.number, line);
    }

    /// Adds what is typed, or puts it in the place of the frequency that was opened.
    pub fn save_sat_channel(&mut self) -> Result<(), String> {
        let form = self.channel_form().ok_or("No frequency is open")?.clone();
        let new = self.typed_channel(&form)?;
        let mut channels = SATELLITES[form.satellite].channels.to_vec();
        let place = match form.channel.filter(|c| *c < channels.len()) {
            Some(place) => {
                channels[place] = new;
                place
            }
            None => {
                channels.push(new);
                channels.len() - 1
            }
        };
        self.put_channels(form.satellite, "Frequencies", &channels);
        self.open_channel(place);
        self.say(format!("Saved for {}", SATELLITES[form.satellite].name));
        Ok(())
    }

    pub fn delete_sat_channel(&mut self, channel: usize) {
        let index = self.tracked;
        let mut channels = SATELLITES[index].channels.to_vec();
        if channel < channels.len() {
            channels.remove(channel);
            self.put_channels(index, "Frequencies", &channels);
            self.sat.lists.form = None;
        }
    }

    /// Moves a frequency by one place.
    pub fn move_channel(&mut self, channel: usize, up: bool) {
        let index = self.tracked;
        let mut channels = SATELLITES[index].channels.to_vec();
        let other = match up {
            true => channel.checked_sub(1),
            false => Some(channel + 1),
        };
        let Some(other) = other.filter(|o| channel.max(*o) < channels.len()) else {
            return;
        };
        channels.swap(channel, other);
        self.put_channels(index, "Frequencies", &channels);
        // The form stays with its frequency.
        if let Some(form) = self
            .sat
            .lists
            .form
            .as_mut()
            .filter(|f| f.satellite == index)
        {
            form.channel = form.channel.map(|c| match c {
                c if c == channel => other,
                c if c == other => channel,
                c => c,
            });
        }
    }

    /// Down to up, up to down, or both.
    pub fn copy_down_to_up(&mut self) {
        let down = self.text(DOWN).to_string();
        self.texts.insert(UP, down);
        self.wants_up();
    }

    pub fn copy_up_to_down(&mut self) {
        let up = self.text(UP).to_string();
        self.texts.insert(DOWN, up);
    }

    pub fn swap_down_and_up(&mut self) {
        let (down, up) = (self.text(DOWN).to_string(), self.text(UP).to_string());
        self.texts.extend([(DOWN, up), (UP, down)]);
        self.wants_up();
    }

    /// Something that only sends has no second frequency.
    fn wants_up(&mut self) {
        if let Some(form) = &mut self.sat.lists.form
            && form.kind == Kind::Beacon
        {
            form.kind = Kind::Repeater;
        }
    }

    /// Whether somebody has changed the frequencies, so that those of the database can come back.
    pub fn has_own_channels(&self, index: usize) -> bool {
        let line = self.satellite_line(SATELLITES[index].number);
        line.is_some_and(|l| l["own"] == true && l["made"] != true)
    }

    /// Takes the frequencies of the database again.
    pub fn reset_channels(&mut self, index: usize) {
        if !self.has_own_channels(index) {
            return self.say("The frequencies are those of the database");
        }
        self.remember_satellites("Frequencies");
        let satellite = &SATELLITES[index];
        // The database can have learned something since.
        let new = self.catalog.entry(satellite.number);
        if let Some(entry) = new.filter(|_| satellite.added).cloned() {
            let line = entry.line.clone();
            self.sat.lists.came_as(satellite.number, line);
        }
        let first = self.first_channels(index).unwrap_or_default();
        let mut line = self.satellite_line_now(index);
        line["channels"] = first.iter().map(line_of_channel).collect();
        if let Some(line) = line.as_object_mut() {
            line.remove("own");
            line.remove("before");
        }
        self.put_satellite_line(satellite.number, line);
        self.sat.lists.form = None;
        self.say(format!("{} has the values of the database", satellite.name));
    }

    // Satellites that the database lacks

    /// Opens the form for a satellite that is in no list.
    pub fn begin_by_hand(&mut self) {
        self.show_sat(View::Details);
        self.texts
            .extend([(NUMBER, String::new()), (CALLED, String::new())]);
        self.sat.lists.by_hand = true;
        self.sat.lists.open = false;
        self.edit(NUMBER);
    }

    pub fn add_by_hand(&mut self, number: &str, name: &str) -> Result<(), String> {
        let number = number.trim().parse::<u64>().ok();
        let number = number
            .filter(|n| (1..1_000_000_000).contains(n) && ![SUN, MOON].contains(n))
            .ok_or("Type the number from the NORAD catalog, such as 25544")?;
        let found = self.all_satellites(&number.to_string(), Only::All);
        if let Some(entry) = found.into_iter().find(|e| e.number == number) {
            self.sat.lists.by_hand = false;
            self.open_entry(&entry);
            self.sat.lists.open = true;
            self.say(format!("{} is in the list already", entry.name));
            return Ok(());
        }
        let name = name.trim();
        if name.is_empty() {
            return Err("Type a name for the satellite".into());
        }
        self.remember_satellites("Satellite");
        let line = json!({
            "name": name, "weather": false, "channels": [], "own": true, "made": true, "favorite": true,
        });
        self.put_satellite_line(number, line);
        let index = SATELLITES
            .place(number)
            .ok_or("This satellite cannot be added")?;
        self.sat.lists.by_hand = false;
        self.sat.lists.open = true;
        self.track(index);
        self.sky.load(now(), &[index]);
        self.say(format!("{} is in the list", SATELLITES[index].name));
        Ok(())
    }

    /// Whether a person has added the whole satellite.
    pub fn is_by_hand(&self, index: usize) -> bool {
        let line = self.satellite_line(SATELLITES[index].number);
        line.is_some_and(|l| l["made"] == true)
    }

    /// Whether it was added by hand and deleted. Its position stays until the app ends.
    pub fn is_deleted(&self, index: usize) -> bool {
        let satellite = &SATELLITES[index];
        satellite.added
            && !self.sat.lists.first.contains_key(&satellite.number)
            && !self.config.set.contains_key(&key_of(satellite.number))
    }

    /// Deletes a satellite that was added by hand.
    pub fn delete_by_hand(&mut self, index: usize) {
        if !self.is_by_hand(index) {
            return;
        }
        self.remember_satellites("Satellite");
        let number = SATELLITES[index].number;
        for mut group in self.sat.lists.groups.clone() {
            if group.numbers.contains(&number) {
                group.numbers.retain(|n| *n != number);
                self.put_satellite_group(&group);
            }
        }
        self.config.set.remove(&key_of(number));
        self.unsaved = true;
        self.learn_line(number);
        if self.tracked == index {
            let next = self.satellites_wanted().first().copied();
            self.track(next.unwrap_or(0));
        }
        (self.sat.lists.open, self.sat.lists.form) = (false, None);
        self.say(format!("{} is deleted", SATELLITES[index].name));
    }

    // What is typed

    /// The fields of the form that count for this kind.
    pub fn form_shows(form: &Form, field: &str) -> bool {
        match field {
            UP => form.kind != Kind::Beacon,
            WIDTH => form.kind == Kind::Transponder,
            TONE | ARM => form.kind == Kind::Repeater,
            _ => true,
        }
    }

    /// Enter was pressed.
    pub fn enter_satellite_field(&mut self, field: &str) {
        let done = match field {
            NUMBER if self.text(CALLED).trim().is_empty() => {
                self.edit(CALLED);
                Ok(())
            }
            NUMBER | CALLED => self.add_typed_satellite(),
            GROUP => {
                self.save_typed_group();
                Ok(())
            }
            LINK | LINK_NAME => {
                self.add_typed_link();
                Ok(())
            }
            _ => self.save_sat_channel(),
        };
        self.tell_wrong(done);
    }

    pub fn add_typed_satellite(&mut self) -> Result<(), String> {
        let (number, name) = (self.text(NUMBER).to_string(), self.text(CALLED).to_string());
        self.add_by_hand(&number, &name)
    }

    pub fn tell_wrong(&mut self, done: Result<(), String>) {
        if let Err(e) = done {
            self.say(e);
        }
    }

    /// Tab was pressed.
    pub fn next_satellite_field(&mut self, field: &'static str, back: bool) {
        let fields: Vec<&'static str> = match field {
            NUMBER | CALLED => vec![NUMBER, CALLED],
            LINK | LINK_NAME => vec![LINK, LINK_NAME],
            GROUP => vec![GROUP],
            _ => {
                let form = self.channel_form();
                let shown = |f: &&str| form.is_none_or(|form| Self::form_shows(form, f));
                FORM.into_iter().filter(shown).collect()
            }
        };
        let place = fields.iter().position(|f| *f == field).unwrap_or(0);
        self.editing = crate::reader::beside(&fields, place, back);
    }

    // Groups

    fn put_satellite_group(&mut self, group: &Group) {
        let line = json!({"name": group.name, "satellites": group.numbers});
        let key = format!("{GROUP_KEY}{}", group.id);
        self.config.set.insert(key, line.to_string());
        self.unsaved = true;
        self.learn_groups();
    }

    /// A name that no other group has.
    fn group_name(&self, name: &str, id: Option<&str>) -> Result<&'static str, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Type a name for the group".into());
        }
        let same = |other: &str| other.to_lowercase() == name.to_lowercase();
        let mut others = self.sat.lists.groups.iter().filter(|g| Some(&*g.id) != id);
        if USUAL.iter().any(|u| same(u)) || others.any(|g| same(g.name)) {
            return Err(format!("There is a group \"{name}\" already"));
        }
        Ok(keep(name))
    }

    /// Makes a new group and returns its id.
    pub fn add_group(&mut self, name: &str) -> Result<String, String> {
        let name = self.group_name(name, None)?;
        self.remember_satellites("Groups");
        let time = (now() * 1e3) as u64;
        let free = |n: &u64| self.sat.lists.group(&format!("{n:x}")).is_none();
        let id = format!("{:x}", (time..).find(free).unwrap_or(time));
        self.put_satellite_group(&Group {
            id: id.clone(),
            name,
            numbers: Vec::new(),
        });
        Ok(id)
    }

    pub fn rename_group(&mut self, id: &str, name: &str) -> Result<(), String> {
        let name = self.group_name(name, Some(id))?;
        let group = self.sat.lists.group(id).cloned();
        let mut group = group.ok_or("This group is gone")?;
        self.remember_satellites("Groups");
        let shown = self.option(SHOWN) == group.name;
        group.name = name;
        self.put_satellite_group(&group);
        if shown {
            self.set_option(SHOWN, name);
        }
        Ok(())
    }

    pub fn delete_group(&mut self, id: &str) {
        let Some(group) = self.sat.lists.group(id).cloned() else {
            return;
        };
        self.remember_satellites("Groups");
        self.config.set.remove(&format!("{GROUP_KEY}{id}"));
        self.unsaved = true;
        self.learn_groups();
        self.note_members(&group.numbers);
        self.sat.lists.renames = None;
        self.say(format!("The group {} is deleted", group.name));
    }

    /// Puts a satellite into a group or takes it out.
    pub fn put_in_group(&mut self, id: &str, number: u64, on: bool) {
        let Some(mut group) = self.sat.lists.group(id).cloned() else {
            return;
        };
        if group.numbers.contains(&number) == on {
            return;
        }
        self.remember_satellites("Groups");
        match on {
            true => group.numbers.push(number),
            false => group.numbers.retain(|n| *n != number),
        }
        self.put_satellite_group(&group);
        self.note_members(&[number]);
    }

    /// The settings keep what is known about the members of groups.
    fn note_members(&mut self, numbers: &[u64]) {
        for number in numbers {
            if let Some(index) = SATELLITES.place(*number).filter(|i| SATELLITES[*i].added) {
                let line = self.satellite_line_now(index);
                self.put_satellite_line(*number, line);
            }
        }
    }

    /// The groups with this satellite.
    pub fn groups_of(&self, number: u64) -> Vec<&'static str> {
        let groups = self.sat.lists.groups.iter();
        let groups = groups.filter(|g| g.numbers.contains(&number));
        groups.map(|g| g.name).collect()
    }

    /// Adds the typed group, with the followed satellite in it, or gives one its new name.
    pub fn save_typed_group(&mut self) {
        let name = self.text(GROUP).to_string();
        let done = match self.sat.lists.renames.take() {
            Some(id) => {
                let done = self.rename_group(&id, &name);
                if done.is_err() {
                    self.sat.lists.renames = Some(id);
                }
                done
            }
            None => self.add_group(&name).map(|id| {
                let before = self.sat.lists.undo.take();
                self.put_in_group(&id, SATELLITES[self.tracked].number, true);
                self.sat.lists.undo = before;
            }),
        };
        match done {
            Ok(()) => _ = self.texts.insert(GROUP, String::new()),
            Err(e) => self.say(e),
        }
    }

    // Links

    pub fn satellite_links(&self, index: usize) -> Vec<Link> {
        let satellite = &SATELLITES[index];
        let number = satellite.number;
        let link = |name: &str, address: String| Link {
            name: name.into(),
            address,
            own: None,
        };
        let mut all = Vec::new();
        if !satellite.is_body() {
            all.push(link("AMSAT status", "https://www.amsat.org/status/".into()));
            let page = format!("https://db.satnogs.org/satellite/{number}/");
            all.push(link("SatNOGS", page));
            let site = self.catalog.entry(number).and_then(|e| address(&e.site));
            all.extend(site.map(|s| link("Website", s)));
        }
        let line = self.satellite_line(number).unwrap_or_default();
        let own = line["links"].as_array().into_iter().flatten().enumerate();
        all.extend(own.filter_map(|(i, l)| {
            let address = address(l["address"].as_str()?)?;
            let name = l["name"].as_str().unwrap_or_default().trim();
            let name = match name.is_empty() {
                true => address.split("://").last().unwrap_or(&address),
                false => name,
            };
            Some(Link {
                name: name.into(),
                own: Some(i),
                address,
            })
        }));
        all
    }

    pub fn open_satellite_link(&mut self, link: &Link) {
        self.shared.open = Some(link.address.clone());
    }

    pub fn add_link(&mut self, index: usize, to: &str, name: &str) -> Result<(), String> {
        let to = address(to).ok_or("Type the address of a page, such as www.amsat.org")?;
        self.remember_satellites("Links");
        let mut line = self.satellite_line_now(index);
        let mut links = line["links"].as_array().cloned().unwrap_or_default();
        links.push(json!({"name": name.trim(), "address": to}));
        line["links"] = links.into();
        self.put_satellite_line(SATELLITES[index].number, line);
        Ok(())
    }

    pub fn add_typed_link(&mut self) {
        let (to, name) = (
            self.text(LINK).to_string(),
            self.text(LINK_NAME).to_string(),
        );
        match self.add_link(self.tracked, &to, &name) {
            Ok(()) => self
                .texts
                .extend([(LINK, String::new()), (LINK_NAME, String::new())]),
            Err(e) => self.say(e),
        }
    }

    /// Takes out one of the own links.
    pub fn remove_link(&mut self, index: usize, own: usize) {
        let mut line = self.satellite_line_now(index);
        let mut links = line["links"].as_array().cloned().unwrap_or_default();
        if own < links.len() {
            self.remember_satellites("Links");
            links.remove(own);
            match links.is_empty() {
                true => _ = line.as_object_mut().and_then(|l| l.remove("links")),
                false => line["links"] = links.into(),
            }
            self.put_satellite_line(SATELLITES[index].number, line);
        }
    }

    // The table

    /// A satellite that the app knows, as the list of all has it.
    fn entry_at(&self, index: usize) -> Arc<Entry> {
        let s = &SATELLITES[index];
        let known = self.sat.lists.changed.get(&s.number);
        let known = known.or_else(|| self.catalog.entry(s.number)).cloned();
        known.unwrap_or_else(|| {
            let entry = Entry::new(s.number, s.name.into(), String::new(), line_of(s), None);
            Arc::new(entry)
        })
    }

    /// What the database says about it, in words.
    fn state_of(&self, entry: &Entry, index: Option<usize>) -> &'static str {
        match self.catalog.entry(entry.number) {
            _ if index.is_some_and(|i| SATELLITES[i].is_body()) => "Always there",
            Some(e) if e.state == "future" => "Not in orbit yet",
            Some(e) if e.works => "Working, amateur",
            Some(_) => "Working",
            None if index.is_some_and(|i| self.is_by_hand(i)) => "Added by hand",
            None if self.catalog.is_empty() => "Not known",
            // The database lists only those of which somebody hears something.
            None => "Not heard",
        }
    }

    /// The lines of the table as they are now.
    pub fn data_rows(&self) -> Vec<Row> {
        let lists = &self.sat.lists;
        let (text, only) = (self.text(FIND).trim(), lists.only);
        let some = |all: Vec<Arc<Entry>>| find(all.iter(), text, only);
        let entries = match &lists.scope {
            Scope::All => self.all_satellites(text, only),
            Scope::Favorites => {
                let all = (0..SATELLITES.len()).filter(|i| self.has_satellite(*i));
                some(all.map(|i| self.entry_at(i)).collect())
            }
            Scope::Group(id) => {
                let numbers = lists.group(id).map_or(&[][..], |g| &g.numbers).iter();
                let entry = |n: &u64| match SATELLITES.place(*n) {
                    Some(index) => Some(self.entry_at(index)),
                    None => self.catalog.entry(*n).cloned(),
                };
                some(numbers.filter_map(entry).collect())
            }
        };
        let now = now();
        let mut rows: Vec<Row> = entries
            .into_iter()
            .map(|entry| self.data_row(entry, now))
            .collect();
        let (column, back) = lists.sort;
        // What was typed has the best first.
        if column != Column::Name || back || text.is_empty() {
            let name = |r: &Row| {
                let name = r.entry.name.to_lowercase();
                (name.starts_with(|c: char| c.is_ascii_digit()), name)
            };
            // Equal ones go by their names, which costs more than the rest and is done once.
            rows.sort_by_cached_key(name);
            match column {
                Column::Name => {}
                Column::Favorite => rows.sort_by_key(|r| !r.favorite),
                Column::Number => rows.sort_by_key(Row::number),
                Column::Frequencies => rows.sort_by_key(|r| r.entry.frequencies()),
                Column::State => rows.sort_by_key(|r| r.state),
                Column::Age => {
                    let age = |r: &Row| r.age.unwrap_or(f64::INFINITY);
                    rows.sort_by(|a, b| age(a).total_cmp(&age(b)));
                }
                Column::Source => rows.sort_by(|a, b| a.source.cmp(&b.source)),
                // Those without a group are of least interest.
                Column::Groups => {
                    rows.sort_by(|a, b| {
                        (a.groups.is_empty(), &a.groups).cmp(&(b.groups.is_empty(), &b.groups))
                    });
                }
                Column::Links => rows.sort_by_key(|r| r.links),
            }
            if back {
                rows.reverse();
            }
        }
        rows
    }

    fn data_row(&self, entry: Arc<Entry>, now: f64) -> Row {
        let index = SATELLITES.place(entry.number);
        let epoch = match index {
            Some(i) if SATELLITES[i].is_body() => None,
            Some(i) => self.sky.epoch(i, now).map(|e| e.0),
            None => entry.epoch,
        };
        let source = index.map(|i| self.orbit_source(i)).unwrap_or_default();
        Row {
            favorite: index.is_some_and(|i| self.has_satellite(i)),
            state: self.state_of(&entry, index),
            age: epoch.map(|e| now - e),
            source: match source.is_empty() && index.is_none() && entry.tle.is_some() {
                true => "SatNOGS".into(),
                false => source,
            },
            groups: self.groups_of(entry.number).join(", "),
            links: match index {
                Some(index) => self.satellite_links(index).len(),
                None => 2 + usize::from(address(&entry.site).is_some()),
            },
            entry,
        }
    }

    /// The same for drawing. They are looked up again when something was changed, and once a second.
    pub fn shown_rows(&self) -> Rc<Vec<Row>> {
        let lists = &self.sat.lists;
        let asked: Asked = (
            lists.changes,
            now() as u64,
            lists.scope.clone(),
            self.text(FIND).trim().to_string(),
            lists.only,
            lists.sort,
        );
        let mut table = lists.table.borrow_mut();
        if let Some((same, rows)) = table.as_ref()
            && *same == asked
        {
            return rows.clone();
        }
        let rows = Rc::new(self.data_rows());
        *table = Some((asked, rows.clone()));
        rows
    }

    /// Sorts by a column, or turns the order around.
    pub fn sort_rows(&mut self, column: Column) {
        let (now, back) = self.sat.lists.sort;
        self.sat.lists.sort = (column, now == column && !back);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_people_type() {
        assert_eq!(number(" 145,96 "), Some(145.96));
        assert_eq!(number(""), Some(0.0));
        assert_eq!((number("inf"), number("1.2.3")), (None, None));
        assert_eq!(mhz_text(145.96), "145.960");
        assert_eq!(mhz_text(2400.25), "2400.250");
        assert_eq!(mhz_text(435.1234), "435.1234");
        assert_eq!(
            address("www.amsat.org/a").unwrap(),
            "https://www.amsat.org/a"
        );
        assert_eq!(address("http://a.org").unwrap(), "http://a.org");
        for wrong in [
            "",
            "amsat",
            "file:///etc/passwd",
            "javascript://a.b",
            "a.org b",
        ] {
            assert_eq!(address(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn says_how_old_an_orbit_is() {
        let words = [None, Some(-5.0), Some(7200.0), Some(3.0 * 86_400.0)].map(age_words);
        assert_eq!(words, ["None yet", "New", "2 h", "3 days"]);
    }

    #[test]
    fn a_name_cannot_look_like_a_mark() {
        let line = json!({"name": NO_FAVORITE, "comment": BY_GROUP}).to_string();
        assert!(!line.contains(NO_FAVORITE) && !line.contains(BY_GROUP));
        assert!(json!({"favorite": false}).to_string().contains(NO_FAVORITE));
        assert!(json!({"favorite": "group"}).to_string().contains(BY_GROUP));
    }

    #[test]
    fn every_built_in_frequency_has_a_kind() {
        let kinds: Vec<Kind> = BUILT_IN[0].channels.iter().map(Kind::of).collect();
        assert_eq!(
            kinds,
            [Kind::Beacon, Kind::Repeater, Kind::Repeater, Kind::Beacon]
        );
        assert_eq!(Kind::of(&BUILT_IN[1].channels[0]), Kind::Transponder);
        // What is written says the same again.
        for satellite in &BUILT_IN {
            let again = channels_of(&line_of(satellite)).unwrap();
            assert_eq!(again, satellite.channels);
        }
    }
}
