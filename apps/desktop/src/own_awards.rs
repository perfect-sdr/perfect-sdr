// SPDX-License-Identifier: MPL-2.0

//! Awards of one's own: which there are and in what order, a form for everything that a file can say, and files to give
//! to others. The files are those of `crates/entity/awards/README.md`.

use std::path::{Path, PathBuf};

use gpui::Context;
use perfect_sdr_entity::{
    Award, BANDS, Class, Kind, List, MODES, Proof, SATELLITE, Satellites, built_in_text,
};
use perfect_sdr_logbook::write_safely;
use toml::{Table, Value};

use crate::award_lists::MIXED;
use crate::awards::folder;
use crate::files::{self, Folder};
use crate::records::plural;
use crate::station::{Screen, Station};
use crate::words::t;

/// Ids in the order of the list; a minus in front hides one.
pub const ORDER: &str = "Order of awards";
/// The name of the file, which is the id of the award.
pub const FILE: &str = "Own award file";
/// Where the format is explained.
pub const FORMAT: &str =
    "https://github.com/perfect-sdr/perfect-sdr/blob/main/crates/entity/awards/README.md";

/// How something of an award is put in.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Input {
    Text,
    Number,
    /// Numbers with commas between.
    Numbers,
    /// Conditions with semicolons between.
    Conditions,
    /// A number, or `each`.
    Year,
    /// `KEY = Name; KEY = Name`.
    Pairs,
    /// `20 m = 100; 40 m = 50`.
    Counts,
    Truth,
    /// One of these, the first of which need not be written down.
    One,
    /// Any of these.
    Some,
}

/// A line of the form.
pub struct Field {
    /// Its name in the file.
    pub name: &'static str,
    pub label: &'static str,
    /// The text of the app that is typed into.
    pub text: &'static str,
    pub input: Input,
    /// What stands in the empty field.
    pub empty: &'static str,
}

const fn field(
    name: &'static str,
    label: &'static str,
    text: &'static str,
    input: Input,
    empty: &'static str,
) -> Field {
    Field {
        name,
        label,
        text,
        input,
        empty,
    }
}

/// The parts of the form with their lines.
pub const FIELDS: &[(&str, &[Field])] = &[
    (
        "The award",
        &[
            field(
                "name",
                "Full name",
                "Own award name",
                Input::Text,
                "Such as Squares on 2 m",
            ),
            field(
                "short",
                "Short name",
                "Own award short",
                Input::Text,
                "Stands in the list",
            ),
            field(
                "about",
                "Description",
                "Own award about",
                Input::Text,
                "What it is for",
            ),
            field(
                "link",
                "Address of the rules",
                "Own award link",
                Input::Text,
                "https://",
            ),
        ],
    ),
    (
        "What is counted",
        &[
            field("counts", "Counted", "Own award counts", Input::One, ""),
            field("also", "Counted besides", "Own award also", Input::Some, ""),
            field(
                "field",
                "Field of ADIF",
                "Own award field",
                Input::Text,
                "Such as ARRL_SECT",
            ),
            field(
                "grid_places",
                "Places of a grid square",
                "Own award grid places",
                Input::One,
                "",
            ),
            field(
                "per_band",
                "Each band counts again",
                "Own award per band",
                Input::Truth,
                "",
            ),
            field(
                "contacts",
                "Contacts for each",
                "Own award contacts",
                Input::Number,
                "1",
            ),
            field(
                "per_day",
                "On one day",
                "Own award per day",
                Input::Truth,
                "",
            ),
        ],
    ),
    (
        "How many are needed",
        &[
            field(
                "need",
                "For the first class",
                "Own award need",
                Input::Number,
                "Empty for a collection",
            ),
            field(
                "levels",
                "Higher classes",
                "Own award levels",
                Input::Numbers,
                "Such as 150, 200",
            ),
            field(
                "need_on",
                "Other numbers for a band or mode",
                "Own award need on",
                Input::Counts,
                "Such as 160 m = 50; CW = 300",
            ),
            field(
                "band_need",
                "Only single bands, with their numbers",
                "Own award band numbers",
                Input::Counts,
                "Such as 6 m = 100; 2 m = 50",
            ),
            field(
                "each_band",
                "That many on every chosen band",
                "Own award each band",
                Input::Truth,
                "",
            ),
            field(
                "split",
                "Lines of the totals",
                "Own award split",
                Input::Some,
                "",
            ),
        ],
    ),
    (
        "Which contacts count",
        &[
            field(
                "confirm",
                "Confirmed by",
                "Own award confirm",
                Input::Some,
                "",
            ),
            field(
                "bands",
                "Only these bands",
                "Own award bands",
                Input::Some,
                "",
            ),
            field(
                "without",
                "Not these bands",
                "Own award without",
                Input::Some,
                "",
            ),
            field(
                "modes",
                "Only these modes",
                "Own award modes",
                Input::Some,
                "",
            ),
            field(
                "satellites",
                "Through satellites",
                "Own award satellites",
                Input::One,
                "",
            ),
            field(
                "repeaters",
                "Repeaters and internet count",
                "Own award repeaters",
                Input::Truth,
                "",
            ),
            field(
                "deleted",
                "Deleted countries",
                "Own award deleted",
                Input::One,
                "",
            ),
            field(
                "within",
                "Only these countries",
                "Own award within",
                Input::Numbers,
                "DXCC numbers, such as 230, 206",
            ),
            field(
                "where",
                "Conditions",
                "Own award where",
                Input::Conditions,
                "Such as TX_PWR at most 5; CONT is EU",
            ),
            field(
                "since",
                "First day",
                "Own award since",
                Input::Text,
                "Such as 2026-01-01",
            ),
            field(
                "until",
                "Last day",
                "Own award until",
                Input::Text,
                "Such as 2026-12-31",
            ),
            field(
                "year",
                "Year",
                "Own award year",
                Input::Year,
                "2026, or each for every year",
            ),
            field(
                "credit",
                "Name of the credit",
                "Own award credit",
                Input::Text,
                "As in ADIF, such as DXCC",
            ),
        ],
    ),
    (
        "What there is",
        &[
            field(
                "items",
                "All that counts",
                "Own award items",
                Input::Pairs,
                "Such as MUC = Munich; BER = Berlin",
            ),
            field(
                "numbers",
                "Or numbers from 1 to",
                "Own award last number",
                Input::Number,
                "Such as 40",
            ),
            field(
                "items_file",
                "Or a file with all of them",
                "Own award items file",
                Input::Text,
                "Such as my-list.csv",
            ),
            field(
                "same",
                "Counts as another",
                "Own award same",
                Input::Pairs,
                "Such as DC = MD",
            ),
            field("list", "Names from", "Own award list", Input::One, ""),
            field(
                "complete",
                "All that counts is in that list",
                "Own award complete",
                Input::Truth,
                "",
            ),
            field(
                "points",
                "Counts points of that list",
                "Own award points",
                Input::Truth,
                "",
            ),
        ],
    ),
];

/// The name of the endorsements in a file, which have a form of their own.
const ROWS: &str = "rows";

/// The lines of the form for an endorsement.
pub const ROW_FIELDS: &[Field] = &[
    field(
        "label",
        "Name of the line",
        "Own row label",
        Input::Text,
        "Such as With 5 W",
    ),
    field(
        "need",
        "For the first class",
        "Own row need",
        Input::Number,
        "As in the award",
    ),
    field(
        "levels",
        "Higher classes",
        "Own row levels",
        Input::Numbers,
        "Such as 150, 200",
    ),
    field(
        "credit",
        "Name of the credit",
        "Own row credit",
        Input::Text,
        "As in ADIF, such as DXCC",
    ),
    field(
        "bands",
        "Only these bands",
        "Own row bands",
        Input::Some,
        "",
    ),
    field(
        "modes",
        "Only these modes",
        "Own row modes",
        Input::Some,
        "",
    ),
    field(
        "satellites",
        "Through satellites",
        "Own row satellites",
        Input::One,
        "",
    ),
    field(
        "where",
        "Conditions",
        "Own row where",
        Input::Conditions,
        "Such as TX_PWR at most 5; CONT is EU",
    ),
    field(
        "since",
        "First day",
        "Own row since",
        Input::Text,
        "Such as 2026-01-01",
    ),
    field(
        "until",
        "Last day",
        "Own row until",
        Input::Text,
        "Such as 2026-12-31",
    ),
];

pub fn fields() -> impl Iterator<Item = &'static Field> {
    FIELDS.iter().flat_map(|part| part.1)
}

impl Field {
    /// Whether it is typed.
    pub fn is_typed(&self) -> bool {
        !matches!(self.input, Input::Truth | Input::One | Input::Some)
    }

    fn is_of_row(&self) -> bool {
        ROW_FIELDS.iter().any(|f| f.text == self.text)
    }

    /// What can be chosen, as the file says it.
    pub fn choices(&self) -> Vec<&'static str> {
        match self.name {
            "counts" | "also" => Kind::all_names(),
            "confirm" => Proof::ALL.map(Proof::label).to_vec(),
            "bands" | "without" => BANDS.into_iter().chain([SATELLITE]).collect(),
            "modes" => {
                // CW is both, a kind and a single one.
                let single = MODES.into_iter().filter(|m| *m != "CW");
                Class::ALL
                    .map(Class::label)
                    .into_iter()
                    .chain(single)
                    .collect()
            }
            // An endorsement does not have to say it.
            "satellites" if self.is_of_row() => std::iter::once("")
                .chain(Satellites::ALL.map(Satellites::name))
                .collect(),
            "satellites" => Satellites::ALL.map(Satellites::name).to_vec(),
            "deleted" => vec!["yes", "no"],
            "grid_places" => vec!["4", "2", "6"],
            "split" => vec!["class", "mode", "band"],
            "list" => std::iter::once("")
                .chain(List::ALL.map(List::label))
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// What the app says instead of a word of the file.
pub fn choice_words(name: &str, choice: &str) -> String {
    let words = match (name, choice) {
        ("list", "") => "No list",
        ("satellites", "yes") => "Count too",
        ("satellites", "no") => "Don't count",
        ("satellites", "only") => "Only these",
        ("satellites", "apart") => "In a line of their own",
        ("satellites", _) => "As in the award",
        ("deleted", "yes") => "Count",
        ("deleted", _) => "Don't count",
        ("grid_places", "2") => "2, such as JO",
        ("grid_places", "6") => "6, such as JO40HC",
        ("grid_places", _) => "4, such as JO40",
        ("split", "class") => "Kinds of modes",
        ("split", "mode") => "Single modes",
        ("split", _) => "Bands",
        ("counts" | "also", kind) => match kind {
            "entity" => "DXCC countries",
            "european" => "Countries of the WAE list",
            "cq_zone" => "CQ zones",
            "itu_zone" => "ITU zones",
            "continent" => "Continents",
            "state" => "States",
            "county" => "Counties",
            "grid" => "Grid squares",
            "iota" => "Islands (IOTA)",
            "pota" => "Parks (POTA)",
            "sota" => "Summits (SOTA)",
            "wwff" => "Nature areas (WWFF)",
            "dok" => "DOKs",
            "prefix" => "Prefixes",
            "call" => "Callsigns",
            "cq_country" => "Countries of the CQ list",
            "jcc" => "Cities of Japan (JCC)",
            "jcg" => "Guns of Japan (JCG)",
            "ku" => "Wards of Japan (Ku)",
            "aja" => "Cities, guns and wards of Japan",
            "japan_area" => "Call areas of Japan",
            "field" => "Another field of ADIF",
            "own_pota" => "Own parks (POTA)",
            "own_sota" => "Own summits (SOTA)",
            "own_wwff" => "Own nature areas (WWFF)",
            "own_grid" => "Own grid squares",
            other => other,
        },
        (_, "card") => "Card",
        (_, other) => other,
    };
    words.into()
}

/// Where an award comes from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    BuiltIn,
    /// A file of the person that takes the place of a built-in one.
    Changed,
    Own,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::BuiltIn => "Built in",
            Source::Changed => "Changed by you",
            Source::Own => "Your own",
        }
    }
}

/// The form that is open.
#[derive(Clone, Debug, Default)]
pub struct Form {
    /// The award that is changed, or nothing for a new one.
    pub id: Option<String>,
    /// What is not typed, and what this form does not know.
    pub table: Table,
    /// How it would count, or what is wrong.
    pub trial: Option<Result<Vec<String>, String>>,
    pub row: Option<RowForm>,
}

/// The endorsement that is open in the form.
#[derive(Clone, Debug, Default)]
pub struct RowForm {
    /// Its place, or nothing for a new one.
    pub at: Option<usize>,
    pub table: Table,
}

/// What is open on this part of the screen.
#[derive(Default)]
pub struct Own {
    pub chosen: Option<String>,
    pub form: Option<Form>,
    /// Delete was pressed once.
    pub sure: bool,
}

/// Names of texts that are typed for a moment.
fn typed() -> impl Iterator<Item = &'static str> {
    use crate::{award_lists, award_marks, awards};
    let others = [
        FILE,
        awards::FROM,
        awards::TO,
        award_lists::FIND,
        award_marks::FIND,
        crate::award_overview::FIND_AWARD,
    ];
    fields()
        .filter(|f| f.is_typed())
        .map(|f| f.text)
        .chain(others)
}

/// What the screen begins with.
pub fn texts() -> impl Iterator<Item = (&'static str, String)> {
    typed().chain([ORDER]).map(|name| (name, String::new()))
}

pub fn options() -> [(&'static str, &'static str); 4] {
    use crate::award_lists::{EACH, EACH_CHOICES, PART, PARTS};
    use crate::awards::{VIEW, VIEWS};
    [
        (VIEW, VIEWS[0]),
        (PART, PARTS[1]),
        (EACH, EACH_CHOICES[0]),
        (crate::award_overview::LISTED, crate::awards::ALL),
    ]
}

/// What is not kept over a restart.
pub fn passing() -> impl Iterator<Item = &'static str> {
    typed().chain(options().map(|o| o.0))
}

/// What stands above the explanation of a line of the form, whose key only the app knows.
pub fn title(key: &str) -> Option<&'static str> {
    let field = fields()
        .chain(ROW_FIELDS)
        .find(|f| f.text == key)
        .map(|f| f.label);
    field.or(match key {
        FILE => Some("Name of the file"),
        crate::award_lists::PART => Some("Parts of an award"),
        crate::award_lists::EACH => Some("Contacts of each"),
        crate::award_lists::FIND => Some("Search"),
        crate::awards::DAYS => Some("Which days count"),
        crate::awards::PROOFS => Some("Confirmed by"),
        "Award files" => Some("Save or print"),
        "Own rows" => Some("Lines of their own"),
        "Award marks" => Some("Applied for and granted"),
        crate::award_overview::OVERVIEW_HELP => Some("Overview"),
        crate::award_overview::WAY => Some("From worked to granted"),
        crate::award_overview::LISTED => Some("Which awards are listed"),
        _ => None,
    })
}

/// A name that a file can have on every system.
pub fn id_for(name: &str) -> String {
    let plain = perfect_sdr_logbook::cabrillo::plain(name).to_lowercase();
    let mut id = String::new();
    for c in plain.chars() {
        match c {
            'a'..='z' | '0'..='9' => id.push(c),
            _ if !id.is_empty() && !id.ends_with('-') => id.push('-'),
            _ => {}
        }
    }
    let id: String = id.chars().take(40).collect();
    id.trim_matches('-').to_string()
}

/// The typed text for what a file has.
fn words_of(input: Input, value: &Value) -> String {
    let one = |v: &Value| match v {
        Value::String(t) => t.clone(),
        v => v.to_string(),
    };
    match (input, value) {
        (Input::Numbers, Value::Array(all)) => all.iter().map(one).collect::<Vec<_>>().join(", "),
        (Input::Conditions, Value::Array(all)) => {
            all.iter().map(one).collect::<Vec<_>>().join("; ")
        }
        (Input::Pairs | Input::Counts, Value::Table(all)) => {
            let pair = |(k, v): (&String, &Value)| match one(v) {
                name if name.is_empty() => k.clone(),
                name => format!("{k} = {name}"),
            };
            all.iter().map(pair).collect::<Vec<_>>().join("; ")
        }
        (_, value) => one(value),
    }
}

/// What a file has for a typed text, or nothing if it is empty.
fn value_of(field: &Field, text: &str) -> Result<Option<Value>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let wrong = |what: &str| format!("{}: \"{what}\" is no number", field.label);
    let number = |t: &str| {
        let number = t.trim().parse::<i64>();
        number.map(Value::Integer).map_err(|_| wrong(t.trim()))
    };
    let split = |by: char| text.split(by).map(str::trim).filter(|t| !t.is_empty());
    let value = match field.input {
        Input::Number => number(text)?,
        Input::Numbers => {
            // Spaces are enough between numbers.
            let all = text.split([',', ';', ' ']).filter(|t| !t.is_empty());
            Value::Array(all.map(number).collect::<Result<_, _>>()?)
        }
        Input::Conditions => Value::Array(split(';').map(|t| Value::String(t.into())).collect()),
        Input::Year if text.eq_ignore_ascii_case("each") => Value::String("each".into()),
        Input::Year => number(text)?,
        Input::Pairs | Input::Counts => {
            // A name may have a comma in it.
            let is_one = text.matches('=').count() == 1;
            let by = if is_one || text.contains(';') {
                ';'
            } else {
                ','
            };
            let mut all = Table::new();
            for pair in split(by) {
                let (key, name) = pair.split_once('=').unwrap_or((pair, ""));
                let value = match field.input {
                    Input::Counts => number(name)?,
                    _ => Value::String(name.trim().into()),
                };
                all.insert(key.trim().into(), value);
            }
            Value::Table(all)
        }
        _ => Value::String(text.into()),
    };
    Ok(Some(value))
}

impl Station {
    // Order

    fn award_order(&self) -> Vec<(String, bool)> {
        let one = |t: &str| match t.strip_prefix('-') {
            Some(id) => (id.to_string(), true),
            None => (t.to_string(), false),
        };
        self.text(ORDER).split_whitespace().map(one).collect()
    }

    /// Puts awards into the order of the person. New ones come behind.
    pub fn sort_awards(&self, all: &mut [Award]) {
        let order = self.award_order();
        let place = |a: &Award| order.iter().position(|o| o.0 == a.id).unwrap_or(usize::MAX);
        all.sort_by_key(place);
    }

    pub fn is_award_hidden(&self, id: &str) -> bool {
        self.award_order()
            .iter()
            .any(|(o, hidden)| *hidden && o == id)
    }

    /// Ids of the awards that are not in the list.
    pub fn hidden_awards(&self) -> Vec<String> {
        let order = self.award_order().into_iter();
        order
            .filter_map(|(id, hidden)| hidden.then_some(id))
            .collect()
    }

    /// Changes order and hidden ones and writes them down.
    fn arrange_awards(&mut self, change: impl FnOnce(&mut Vec<(String, bool)>)) {
        let hidden = self.award_order();
        let is_hidden = |id: &str| hidden.iter().any(|(o, hidden)| *hidden && o == id);
        let all = self.awards();
        let ids = all.0.iter().map(|a| (a.id.clone(), is_hidden(&a.id)));
        let mut order: Vec<(String, bool)> = ids.collect();
        change(&mut order);
        let word = |(id, hidden): (String, bool)| if hidden { format!("-{id}") } else { id };
        let words: Vec<String> = order.into_iter().map(word).collect();
        self.texts.insert(ORDER, words.join(" "));
        self.unsaved = true;
        self.awards.all.take();
        self.awards.forget();
    }

    pub fn move_award(&mut self, id: &str, up: bool) {
        self.arrange_awards(|order| {
            let Some(at) = order.iter().position(|o| o.0 == id) else {
                return;
            };
            let to = if up { at.checked_sub(1) } else { Some(at + 1) };
            if let Some(to) = to.filter(|t| *t < order.len()) {
                order.swap(at, to);
            }
        });
    }

    pub fn hide_award(&mut self, id: &str, hide: bool) {
        self.arrange_awards(|order| {
            for one in order.iter_mut().filter(|o| o.0 == id) {
                one.1 = hide;
            }
        });
    }

    /// The order and the choice of the app.
    pub fn usual_award_order(&mut self) {
        self.texts.insert(ORDER, String::new());
        self.unsaved = true;
        self.awards.all.take();
        self.awards.forget();
    }

    // Files

    pub fn award_source(&self, id: &str) -> Source {
        // Reads the folder if nobody has.
        self.awards();
        let own = self.awards.files.borrow().iter().any(|f| f == id);
        match (built_in_text(id).is_some(), own) {
            (true, false) => Source::BuiltIn,
            (true, true) => Source::Changed,
            _ => Source::Own,
        }
    }

    /// The text of the file of an award, own or built in.
    pub fn award_text(&self, id: &str) -> Result<String, String> {
        let own = own_file(id).and_then(|p| std::fs::read_to_string(p).ok());
        let text = own.or_else(|| built_in_text(id).map(String::from));
        text.ok_or_else(|| format!("There is no award \"{id}\""))
    }

    /// Own files that cannot be read, with what is wrong.
    pub fn wrong_awards(&self) -> Vec<(String, String)> {
        let all = self.awards();
        let split = |w: &String| {
            let (file, wrong) = w.split_once(": ").unwrap_or((w, ""));
            let id = file.strip_suffix(".toml").unwrap_or(file);
            (id.to_string(), wrong.to_string())
        };
        all.1.iter().map(split).collect()
    }

    /// Saves the file of an award after looking whether it is good.
    pub fn save_own_award(&mut self, id: &str, text: &str) -> Result<String, String> {
        let id = id_for(id);
        if id.is_empty() {
            return Err("Give the file a name".into());
        }
        let award = read_award(&id, text)?;
        let same = |a: &&Award| a.id != id && a.short.eq_ignore_ascii_case(&award.short);
        if let Some(other) = self.awards().0.iter().find(same) {
            return Err(format!(
                "{} is called {} too. Choose another short name",
                other.name, award.short
            ));
        }
        let path = own_file(&id).ok_or("There is no home folder")?;
        write_safely(&path, text.as_bytes())
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        self.renew_awards();
        self.awards.own.chosen = Some(id);
        Ok(format!("{} is saved", award.short))
    }

    /// Deletes an own file. A built-in award that it changed is there again as it was.
    pub fn delete_own_award(&mut self, id: &str) -> Result<String, String> {
        let source = self.award_source(id);
        let path = own_file(id).filter(|p| p.is_file());
        let path = path.ok_or("Only awards of your own can be deleted")?;
        std::fs::remove_file(&path)
            .map_err(|e| format!("Cannot delete {}: {e}", path.display()))?;
        self.renew_awards();
        (self.awards.own.form, self.awards.own.sure) = (None, false);
        Ok(match source {
            Source::Changed => format!("{id} is as it came with the app"),
            _ => {
                self.awards.own.chosen = None;
                format!("{id} is deleted")
            }
        })
    }

    /// Takes a file with an award into the own ones.
    pub fn import_award(&mut self, path: &Path) -> Result<String, String> {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let wrong = |e: std::io::Error| format!("Cannot read {}: {e}", path.display());
        if std::fs::metadata(path).map_err(wrong)?.len() > 5 << 20 {
            return Err(format!("{} is too large for an award", path.display()));
        }
        let text = std::fs::read_to_string(path).map_err(wrong)?;
        let own = folder().ok_or("There is no home folder")?;
        let is_list = |e: &std::ffi::OsStr| e == "csv" || e == "tsv" || e == "txt";
        if path.extension().is_some_and(is_list) {
            let list = path.file_name().unwrap_or_default().to_string_lossy();
            let to = own.join(&*list);
            write_safely(&to, text.as_bytes())
                .map_err(|e| format!("Cannot write {}: {e}", to.display()))?;
            self.renew_awards();
            return Ok(format!(
                "The list {list} is there. Write its name into the form of an award"
            ));
        }
        if let Some(from) = path.parent() {
            take_list_along(&text, from, &own).map_err(|e| format!("{name}: {e}"))?;
        }
        self.take_award(&name, &text)
    }

    /// The same with the text of a file.
    pub fn take_award(&mut self, name: &str, text: &str) -> Result<String, String> {
        let mut id = id_for(name);
        if id.is_empty() {
            id = "award".into();
        }
        let read = read_award(&id, text).map_err(|e| format!("{name}: {e}"))?;
        // Nothing that is there is lost.
        let is_there = |id: &str| {
            let same = self.award_text(id).is_ok_and(|t| t == text);
            own_file(id).is_some_and(|p| p.is_file()) && !same
        };
        if is_there(&id) {
            let numbered = (2..).map(|n| format!("{id}-{n}"));
            id = { numbered }.find(|id| !is_there(id)).unwrap_or(id);
        }
        self.save_own_award(&id, text)?;
        Ok(format!("{} is in your awards", read.name))
    }

    /// Writes the file of an award into the documents folder, to give it to others.
    pub fn export_award(&mut self, id: &str) -> Result<(String, PathBuf), String> {
        let text = self.award_text(id)?;
        let folder = exchange_folder()?;
        let path = files::free(&folder, id, "toml");
        write_safely(&path, text.as_bytes())
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        if let Some(own) = crate::awards::folder() {
            take_list_along(&text, &own, &folder)?;
        }
        Ok((format!("Saved in {}", path.display()), path))
    }

    /// Lets the person choose files with awards. A phone takes those in the folder for them.
    pub fn choose_award_files(&mut self, cx: &mut Context<Self>) {
        if crate::MOBILE {
            let result = self.import_from_folder();
            self.tell(result);
            return;
        }
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(t("Import")),
        });
        cx.spawn(async move |this, cx| {
            let chosen = paths.await;
            let _ = this.update(cx, |this, cx| {
                match chosen {
                    Ok(Ok(Some(paths))) => {
                        let result = this.import_awards(&paths);
                        this.tell(result);
                    }
                    Ok(Err(e)) => this.say(format!("No window to choose a file: {e}")),
                    _ => return,
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn import_awards(&mut self, paths: &[PathBuf]) -> Result<String, String> {
        let mut last = String::new();
        for path in paths {
            last = self.import_award(path)?;
        }
        Ok(match paths.len() {
            0 | 1 => last,
            n => format!("{} are in your awards", plural(n, "file")),
        })
    }

    /// All award files in the folder where they are also saved to.
    fn import_from_folder(&mut self) -> Result<String, String> {
        let folder = exchange_folder()?;
        let _ = std::fs::create_dir_all(&folder);
        let files = std::fs::read_dir(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let mut paths: Vec<PathBuf> = files.flatten().map(|f| f.path()).collect();
        paths.retain(|p| p.extension().is_some_and(|e| e == "toml"));
        paths.sort();
        match paths.is_empty() {
            true => Err(format!("Put award files into {} first", folder.display())),
            false => self.import_awards(&paths),
        }
    }

    // The form

    /// Opens the form for a new award, or for one that is there.
    pub fn open_award_form(&mut self, id: Option<&str>) {
        let table = id.map(|id| self.award_text(id).and_then(|t| read_table(&t)));
        let mut table = match table.transpose() {
            Ok(table) => table.unwrap_or_default(),
            Err(e) => return self.say(e),
        };
        if id.is_none() {
            let confirm = ["card", "LoTW"].map(|t| Value::String(t.into()));
            table.insert("counts".into(), Value::String("entity".into()));
            table.insert("confirm".into(), Value::Array(confirm.to_vec()));
        }
        self.type_in(fields(), &mut table);
        self.texts.insert(FILE, id.unwrap_or_default().into());
        self.awards.own.chosen = id.map(String::from);
        self.awards.own.sure = false;
        self.awards.own.form = Some(Form {
            id: id.map(String::from),
            table,
            ..Form::default()
        });
    }

    /// Moves what is typed from a file into the fields.
    fn type_in(&mut self, fields: impl Iterator<Item = &'static Field>, table: &mut Table) {
        for field in fields.filter(|f| f.is_typed()) {
            let words = table.remove(field.name).map(|v| words_of(field.input, &v));
            self.texts.insert(field.text, words.unwrap_or_default());
        }
    }

    /// The file with what was typed.
    fn typed_table(
        &self,
        fields: impl Iterator<Item = &'static Field>,
        table: &Table,
    ) -> Result<Table, String> {
        let mut table = table.clone();
        for field in fields.filter(|f| f.is_typed()) {
            if let Some(value) = value_of(field, self.text(field.text))? {
                table.insert(field.name.into(), value);
            }
        }
        Ok(table)
    }

    // Endorsements

    /// Name and conditions of each line that the award adds to the totals.
    pub fn award_form_rows(&self) -> Vec<(String, String)> {
        let rows = self.awards.own.form.as_ref();
        let rows = rows.and_then(|f| f.table.get(ROWS)?.as_array());
        let one = |row: &Value| {
            let table = row.as_table()?;
            let label = table.get("label").map(|v| words_of(Input::Text, v));
            let about = ROW_FIELDS.iter().filter(|f| f.name != "label");
            let about = about.filter_map(|f| {
                let value = table.get(f.name)?;
                Some(match value {
                    Value::Array(all) if f.input == Input::Some => {
                        let all: Vec<String> =
                            all.iter().map(|v| words_of(Input::Text, v)).collect();
                        all.join(", ")
                    }
                    value => words_of(f.input, value),
                })
            });
            Some((
                label.unwrap_or_default(),
                about.collect::<Vec<_>>().join(", "),
            ))
        };
        rows.into_iter().flatten().filter_map(one).collect()
    }

    /// Opens the form for a line of the totals, a new one or that at this place.
    pub fn open_award_row(&mut self, at: Option<usize>) {
        let Some(form) = &self.awards.own.form else {
            return;
        };
        let rows = form.table.get(ROWS).and_then(Value::as_array);
        let row = at.and_then(|at| rows?.get(at)?.as_table().cloned());
        let mut table = row.unwrap_or_default();
        self.type_in(ROW_FIELDS.iter(), &mut table);
        if let Some(form) = &mut self.awards.own.form {
            form.row = Some(RowForm { at, table });
        }
    }

    pub fn close_award_row(&mut self) {
        if let Some(form) = &mut self.awards.own.form {
            form.row = None;
        }
    }

    /// Puts the line back into the form of the award.
    fn take_award_row(&mut self) -> Result<(), String> {
        let row = self.awards.own.form.as_ref().and_then(|f| f.row.clone());
        let Some(row) = row else {
            return Ok(());
        };
        let table = self.typed_table(ROW_FIELDS.iter(), &row.table)?;
        if !table.contains_key("label") {
            return Err("Give the line a name".into());
        }
        // The same reader that reads the file says what is wrong with it.
        let one = format!(
            "name = \"A\"\nshort = \"A\"\ncounts = \"call\"\n{}",
            rows_text(&table)?
        );
        Award::read("row", &one)?;
        if let Some(form) = &mut self.awards.own.form {
            let rows = form.table.entry(ROWS).or_insert(Value::Array(Vec::new()));
            if let Some(rows) = rows.as_array_mut() {
                match row.at.and_then(|at| rows.get_mut(at)) {
                    Some(old) => *old = Value::Table(table),
                    None => rows.push(Value::Table(table)),
                }
            }
            (form.row, form.trial) = (None, None);
        }
        Ok(())
    }

    pub fn save_award_row(&mut self) {
        if let Err(e) = self.take_award_row() {
            self.say(e);
        }
    }

    pub fn delete_award_row(&mut self, at: usize) {
        let Some(form) = &mut self.awards.own.form else {
            return;
        };
        form.trial = None;
        if let Some(rows) = form.table.get_mut(ROWS).and_then(Value::as_array_mut) {
            if at < rows.len() {
                rows.remove(at);
            }
            if rows.is_empty() {
                form.table.remove(ROWS);
            }
        }
    }

    /// What is chosen but not typed in this form.
    fn table_with(&self, field: &Field) -> Option<&Table> {
        let form = self.awards.own.form.as_ref()?;
        match field.is_of_row() {
            true => Some(&form.row.as_ref()?.table),
            false => Some(&form.table),
        }
    }

    pub fn close_award_form(&mut self) {
        self.awards.own.form = None;
        self.editing = None;
    }

    /// Whether this choice of a line is on.
    pub fn award_choice(&self, field: &Field, choice: &str) -> bool {
        let Some(table) = self.table_with(field) else {
            return false;
        };
        let bare = |t: &str| t.replace(' ', "").to_lowercase();
        let same = |v: &Value| bare(&words_of(Input::Text, v)) == bare(choice);
        match (field.input, table.get(field.name)) {
            (Input::Truth, value) => value.and_then(Value::as_bool).unwrap_or(false),
            (Input::One, Some(value)) => same(value),
            (Input::One, None) => field.choices().first() == Some(&choice),
            // Without a word about it there are all lines.
            (_, None) => field.name == "split",
            (_, Some(Value::Array(all))) => all.iter().any(same),
            (_, Some(value)) => same(value),
        }
    }

    /// A press on a choice of the form.
    pub fn choose_for_award(&mut self, field: &'static Field, choice: &'static str) {
        let on = self.award_choice(field, choice);
        let all = field.choices();
        let count = all.len();
        let chosen: Vec<Value> = all
            .into_iter()
            .filter(|c| self.award_choice(field, c) != (*c == choice))
            .map(|c| Value::String(c.into()))
            .collect();
        let value = match field.input {
            Input::Truth => (!on).then_some(Value::Boolean(true)),
            Input::One if choice.is_empty() => None,
            Input::One => Some(match choice.parse() {
                Ok(number) => Value::Integer(number),
                Err(_) => Value::String(choice.into()),
            }),
            // None of the lines is something else than all of them.
            _ if field.name == "split" => (chosen.len() < count).then_some(Value::Array(chosen)),
            _ => (!chosen.is_empty()).then_some(Value::Array(chosen)),
        };
        let Some(form) = &mut self.awards.own.form else {
            return;
        };
        form.trial = None;
        let table = match (&mut form.row, field.is_of_row()) {
            (Some(row), true) => &mut row.table,
            (_, false) => &mut form.table,
            _ => return,
        };
        match value {
            Some(value) => _ = table.insert(field.name.into(), value),
            None => _ = table.remove(field.name),
        }
    }

    /// The file that the form makes.
    pub fn award_form_text(&self) -> Result<String, String> {
        let form = self.awards.own.form.as_ref().ok_or("No form is open")?;
        write_table(&self.typed_table(fields(), &form.table)?)
    }

    fn form_file(&self) -> String {
        let typed = match self.text(FILE).trim() {
            "" => self.text("Own award short"),
            file => file,
        };
        id_for(typed)
    }

    /// Counts the logbook with the award of the form, without saving it.
    pub fn try_award_form(&mut self) {
        let text = self.take_award_row().and_then(|()| self.award_form_text());
        let trial = text.and_then(|t| self.try_award(&self.form_file(), &t));
        if let Some(form) = &mut self.awards.own.form {
            form.trial = Some(trial);
        }
    }

    /// What an award would count, in some sentences.
    pub fn try_award(&self, id: &str, text: &str) -> Result<Vec<String>, String> {
        let award = read_award(id, text)?;
        let log = self.award_log();
        let names = award.list.and_then(|l| self.names_of(l));
        let countries = self.countries();
        let tally = award.count(
            &log.contacts,
            Default::default(),
            &countries,
            names.as_deref(),
        );
        let totals = tally.totals();
        let mut all = vec![format!(
            "{} worked, {} confirmed",
            totals.worked, totals.confirmed
        )];
        if let Some(need) = tally.scores.first().and_then(|s| s.need) {
            all.push(match tally.is_done(&award) {
                true => "The first class is reached".into(),
                false => format!("{need} are needed"),
            });
        }
        if let Some(missing) = totals.missing {
            all.push(format!("{missing} are missing"));
        }
        let some = tally.items.keys().take(8).map(|key| {
            let name = award.name_of(key, &countries, names.as_deref());
            if name.is_empty() { key.clone() } else { name }
        });
        let some: Vec<String> = some.collect();
        if !some.is_empty() {
            let rest = if tally.items.len() > some.len() {
                ", ..."
            } else {
                ""
            };
            all.push(format!("Counted: {}{rest}", some.join(", ")));
        } else if !log.contacts.is_empty() {
            all.push(format!(
                "None of {} counts",
                plural(log.contacts.len(), "contact")
            ));
        }
        Ok(all)
    }

    /// Saves the award of the form.
    pub fn save_award_form(&mut self) {
        if let Err(e) = self.take_award_row() {
            return self.say(e);
        }
        let id = self.form_file();
        let before = self.awards.own.form.as_ref().and_then(|f| f.id.clone());
        let result = self
            .award_form_text()
            .and_then(|text| self.save_own_award(&id, &text));
        if self.tell(result) {
            // The file has another name now.
            if let Some(old) = before.filter(|b| *b != id)
                && self.award_source(&old) == Source::Own
                && let Some(path) = own_file(&old)
            {
                let _ = std::fs::remove_file(path);
                self.renew_awards();
            }
            self.close_award_form();
        }
    }

    pub fn choose_own_award(&mut self, id: &str) {
        if self.awards.own.chosen.as_deref() != Some(id) {
            self.awards.own.sure = false;
        }
        self.awards.own.chosen = Some(id.into());
        self.awards.own.form = None;
    }

    /// Shows the files of the person in the file manager. A phone has them in its own app for files.
    pub fn open_award_folder(&mut self, cx: &mut Context<Self>) {
        let result = match crate::MOBILE {
            true => exchange_folder(),
            false => folder().ok_or("There is no home folder".into()),
        };
        match result {
            Ok(folder) => {
                let _ = std::fs::create_dir_all(&folder);
                files::show(&folder, cx);
            }
            Err(e) => self.say(e),
        }
    }

    /// Asks once more before an own award is gone.
    pub fn press_delete_award(&mut self, id: &str) {
        if !std::mem::replace(&mut self.awards.own.sure, true) {
            return;
        }
        let result = self.delete_own_award(id);
        self.tell(result);
    }

    /// Opens the form for a new award from anywhere.
    pub fn show_award_form(&mut self) {
        self.set_option(crate::awards::VIEW, crate::awards::OWN);
        self.show(Screen::Awards);
        self.open_award_form(None);
        self.show_award_page(true);
    }

    /// Opens a part of the award that was open last.
    pub fn show_award_part(&mut self, part: &'static str) {
        self.close_lookup();
        self.set_option(crate::awards::VIEW, crate::awards::ONE);
        self.set_option(crate::award_lists::PART, part);
        self.show(Screen::Awards);
        self.show_award_page(false);
    }

    /// Opens an award with its numbers.
    pub fn show_own_award(&mut self, id: &str) {
        self.choose_award(id);
        self.look_at_row(MIXED);
    }
}

fn own_file(id: &str) -> Option<PathBuf> {
    Some(folder()?.join(format!("{id}.toml")))
}

/// Where award files for others are.
fn exchange_folder() -> Result<PathBuf, String> {
    Ok(files::folder(Folder::Documents)?.join("Awards"))
}

pub fn read_table(text: &str) -> Result<Table, String> {
    text.parse()
        .map_err(|e: toml::de::Error| e.message().to_string())
}

/// An endorsement as a file has it.
fn rows_text(row: &Table) -> Result<String, String> {
    let mut table = Table::new();
    table.insert(ROWS.into(), Value::Array(vec![Value::Table(row.clone())]));
    toml::to_string(&table).map_err(|e| e.to_string())
}

/// Reads an award with the lists that are beside the own ones.
pub fn read_award(id: &str, text: &str) -> Result<Award, String> {
    Award::read_with(id, text, |name| list_in(&folder()?, name))
}

/// The text of a list in this folder, and in no other one.
fn list_in(folder: &Path, name: &str) -> Option<String> {
    let path = folder.join(plain_name(name)?);
    let is_small = std::fs::metadata(&path).ok()?.len() <= 5 << 20;
    is_small.then(|| std::fs::read_to_string(path).ok())?
}

fn plain_name(name: &str) -> Option<&str> {
    let is_plain = Path::new(name).file_name().is_some_and(|n| n == name);
    is_plain.then_some(name)
}

/// Copies the list that an award needs along with it, if there is one and it is not there yet.
fn take_list_along(text: &str, from: &Path, to: &Path) -> Result<(), String> {
    let name = read_table(text)?
        .get("items_file")
        .map(|v| words_of(Input::Text, v));
    let Some(name) = name.as_deref().and_then(plain_name) else {
        return Ok(());
    };
    let Some(list) = list_in(from, name) else {
        return Ok(());
    };
    let path = to.join(name);
    if path.exists() {
        return Ok(());
    }
    write_safely(&path, list.as_bytes())
        .map_err(|e| format!("Cannot write {}: {e}", path.display()))
}

/// The file, with its names in the order of the form.
pub fn write_table(table: &Table) -> Result<String, String> {
    let wrong = |e: toml::ser::Error| e.to_string();
    let is_table = |v: &Value| match v {
        Value::Table(_) => true,
        Value::Array(all) => all.iter().any(Value::is_table),
        _ => false,
    };
    let known = fields().map(|f| f.name.to_string());
    let others = table.keys().filter(|k| !fields().any(|f| f.name == *k));
    let names: Vec<String> = known.chain(others.cloned()).collect();
    let mut text = String::new();
    // Tables have to stand behind everything else.
    for last in [false, true] {
        for name in &names {
            let Some(value) = table.get(name).filter(|v| is_table(v) == last) else {
                continue;
            };
            let mut one = Table::new();
            one.insert(name.clone(), value.clone());
            if last {
                text.push('\n');
            }
            text += &toml::to_string(&one).map_err(wrong)?;
        }
    }
    Ok(text)
}

/// The texts of the info buttons.
pub const HELP: &[(&str, &str)] = &[
    (
        "Own awards",
        "All awards of the app and your own ones. Change their order, hide those you don't collect, and make new ones. Each of your awards is a file in the folder awards beside the settings, which you can give to others.",
    ),
    (
        "Copy to change",
        "Makes a file of your own from a built-in award. It takes the place of the built-in one as long as it has the same file name. Delete it to get the one of the app back.",
    ),
    (
        "Own award file",
        "Letters, digits and hyphens. With the name of a built-in award it takes that one's place.",
    ),
    (
        "Own award also",
        "Something else that is added to the number, such as zones besides countries for the CQ DX Marathon.",
    ),
    (
        "Own award field",
        "For \"Another field of ADIF\": everything different that stands in this field counts once.",
    ),
    (
        "Own award need on",
        "A band or mode, an equals sign and the number, and a semicolon before the next one, if less or more is needed there.",
    ),
    (
        "Own award split",
        "Which lines the table of totals has besides Mixed.",
    ),
    (
        "Own award where",
        "A field of ADIF, then is, is not, at most, at least, begins with or ends with, and what it is compared with. The word or separates several things, a semicolon the next condition. All of them have to be true.",
    ),
    (
        "Own row where",
        "A field of ADIF, then is, is not, at most, at least, begins with or ends with, and what it is compared with. The word or separates several things, a semicolon the next condition. All of them have to be true.",
    ),
    (
        "Own award year",
        "Write each for an award that begins again every year, or a year such as 2026 for one that is given only for it.",
    ),
    (
        "Own award items file",
        "For long lists: a file beside your awards with a line for each thing, its sign, a comma and its name. Import puts such a file there.",
    ),
    (
        "Own rows",
        "Lines that the award adds to its totals, each with its own conditions, such as contacts with 5 W. What the award says counts there too.",
    ),
    (
        "Own row credit",
        "The whole name of the credit for this line, as it stands in CREDIT_GRANTED.",
    ),
    (
        "Own award counts",
        "What is collected. Everything that a contact has only once counts once, such as each country.",
    ),
    (
        "Own award confirm",
        "A contact counts as confirmed with any of these. With none chosen no confirmation is needed.",
    ),
    ("Own award bands", "None chosen means all bands."),
    ("Own award modes", "None chosen means all modes."),
    (
        "Own award within",
        "Only stations in these countries, as DXCC numbers with commas between. 230 is Germany, 291 the United States.",
    ),
    (
        "Own award levels",
        "Numbers for the classes after the first one, with commas between.",
    ),
    (
        "Own award per band",
        "The same country on two bands counts twice, as for the DXCC Challenge.",
    ),
    (
        "Own award each band",
        "The number for the first class is needed on each of the chosen bands, as for 5BDXCC.",
    ),
    (
        "Own award band numbers",
        "For awards that are given for each band with a number of its own, as VUCC. Write a band, an equals sign and the number, and a semicolon before the next one.",
    ),
    (
        "Own award contacts",
        "So many contacts are needed before one counts, as the ten of a park activation.",
    ),
    (
        "Own award items",
        "Everything that can be collected: the sign as it is in the log, an equals sign, its name, and a semicolon before the next one. Nothing else counts then, and the app can tell what is missing.",
    ),
    (
        "Own award same",
        "What counts as something else: the sign in the log, an equals sign, and what it counts as.",
    ),
    (
        "Own award list",
        "The app can load names of islands, parks and summits from the programs.",
    ),
    (
        "Own award credit",
        "How the credits of this award begin in the fields CREDIT_SUBMITTED and CREDIT_GRANTED. Without it nothing can be marked as submitted or granted.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_names_for_files() {
        assert_eq!(id_for("Şehirler / 2 m"), "sehirler-2-m");
        assert_eq!(id_for("../dxcc"), "dxcc");
        assert_eq!(id_for("  "), "");
    }

    /// Everything a file of the app says comes through the form as it was.
    #[test]
    fn the_form_keeps_every_award() {
        for id in perfect_sdr_entity::built_in().into_iter().map(|a| a.id) {
            let text = built_in_text(&id).unwrap();
            let before = read_table(text).unwrap();
            let mut after = before.clone();
            for field in fields().filter(|f| f.is_typed()) {
                if let Some(value) = after.remove(field.name) {
                    let words = words_of(field.input, &value);
                    let value = value_of(field, &words).unwrap();
                    after.insert(field.name.into(), value.unwrap());
                }
            }
            let written = write_table(&after).unwrap();
            assert_eq!(read_table(&written).unwrap(), before, "{id}: {written}");
            assert!(Award::read(&id, &written).is_ok(), "{written}");
        }
    }

    /// The form has a line for everything that a file can say.
    #[test]
    fn the_form_knows_the_whole_format() {
        let wrong = Award::read("x", "nonsense = 1").unwrap_err();
        let names = wrong.split_once("Possible: ").unwrap().1;
        for name in names.split(", ").filter(|n| *n != ROWS) {
            assert!(fields().any(|f| f.name == name), "{name}");
        }
        assert_eq!(names.split(", ").count(), fields().count() + 1);
        let row = "name = \"A\"\nshort = \"A\"\ncounts = \"call\"\n[[rows]]\nnonsense = 1";
        let wrong = Award::read("x", row).unwrap_err();
        let names = wrong.split_once("Possible: ").unwrap().1;
        let own: Vec<&str> = ROW_FIELDS.iter().map(|f| f.name).collect();
        assert!(
            names.split(", ").all(|n| own.contains(&n)) && names.split(", ").count() == own.len()
        );
        // Each choice has words of its own.
        let counts = fields().find(|f| f.name == "counts").unwrap();
        for choice in counts.choices() {
            assert_ne!(choice_words("counts", choice), choice);
        }
    }

    #[test]
    fn understands_what_is_typed() {
        let field = |name| fields().find(|f| f.name == name).unwrap();
        let value = |name, text| value_of(field(name), text).unwrap().unwrap().to_string();
        assert_eq!(value("within", "230, 206 291"), "[230, 206, 291]");
        assert_eq!(value("need", " 50 "), "50");
        assert!(
            value_of(field("need"), "many")
                .unwrap_err()
                .contains("many")
        );
        assert_eq!(value_of(field("need"), " "), Ok(None));
        let items = value_of(field("items"), "MUC = Munich, Bavaria; BER").unwrap();
        let items = items.unwrap();
        assert_eq!(items["MUC"].as_str(), Some("Munich, Bavaria"));
        assert_eq!(items["BER"].as_str(), Some(""));
        assert_eq!(words_of(Input::Pairs, &items), "BER; MUC = Munich, Bavaria");
    }
}
