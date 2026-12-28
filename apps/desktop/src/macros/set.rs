// SPDX-License-Identifier: MPL-2.0

//! Sets of macros and the file in which they are kept, `macros.toml`. A set that is saved for somebody else has the same
//! form.

use toml::{Table, Value};

/// So much of each is kept. More is damage.
const SETS: usize = 100;
pub const MOST: usize = 500;
const LETTERS: usize = 20_000;
/// Letters of a name, and of one on a button.
const NAME: usize = 60;
pub const BUTTON: usize = 16;

/// The version of the form of the file.
const FORMAT: i64 = 1;
const HEAD: &str = "# Macros of Perfect SDR: texts that are sent with one press. Change them in the app, or here while it is closed.\n\n";

/// A text that is sent with one press.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Macro {
    pub title: String,
    /// What stands on the button. Empty: the title.
    pub button: String,
    pub group: String,
    pub text: String,
    /// The families of modes in which it is shown, such as `PSK` and `CW`. None: in all of them.
    pub modes: Vec<String>,
    /// It is in the set, but not shown.
    pub is_off: bool,
    /// Goes only into the field for typing, and is not sent.
    pub waits: bool,
    /// The signal does not stop by itself after it.
    pub stays: bool,
    pub new_line: bool,
    /// Empties the field for typing before.
    pub clears: bool,
}

fn short(text: &str, most: usize) -> String {
    let text = text.replace(char::is_control, " ");
    text.trim().chars().take(most).collect()
}

impl Macro {
    pub fn new(title: &str, group: &str, text: &str) -> Self {
        Self {
            title: title.into(),
            group: group.into(),
            text: text.into(),
            ..Default::default()
        }
    }

    /// What stands on the button.
    pub fn label(&self) -> &str {
        match self.button.is_empty() {
            true => &self.title,
            false => &self.button,
        }
    }

    pub fn fits(&self, family: &str) -> bool {
        self.modes.is_empty() || self.modes.iter().any(|m| m.eq_ignore_ascii_case(family))
    }

    /// With names that fit where they are shown, and letters that can be sent.
    pub fn tidy(mut self) -> Self {
        self.title = short(&self.title, NAME);
        self.button = short(&self.button, BUTTON);
        self.group = short(&self.group, NAME);
        let text = self.text.replace("\r\n", "\n").replace(['\r', '\t'], " ");
        let text = text
            .chars()
            .filter(|c| *c == '\n' || !c.is_control())
            .take(LETTERS);
        self.text = text.collect();
        if self.title.is_empty() {
            self.title = match self.button.is_empty() {
                true => short(&self.text, BUTTON),
                false => self.button.clone(),
            };
        }
        if self.title.is_empty() {
            self.title = "Macro".into();
        }
        self
    }

    fn read(table: &Table) -> Option<Self> {
        let text = |name: &str| {
            let text = table.get(name).and_then(Value::as_str);
            text.unwrap_or_default().to_string()
        };
        let truth = |name: &str| table.get(name).and_then(Value::as_bool) == Some(true);
        let modes = table.get("modes").and_then(Value::as_array);
        let modes = modes.into_iter().flatten().filter_map(Value::as_str);
        let one = Self {
            title: text("title"),
            button: text("button"),
            group: text("group"),
            text: text("text"),
            modes: modes.map(|m| short(m, NAME)).collect(),
            is_off: truth("off"),
            waits: truth("into_field"),
            stays: truth("stays"),
            new_line: truth("new_line"),
            clears: truth("clears_field"),
        };
        let is_empty = one.title.is_empty() && one.text.is_empty() && one.button.is_empty();
        (!is_empty).then(|| one.tidy())
    }

    fn write(&self) -> Value {
        let mut table = Table::new();
        for (name, text) in [
            ("title", &self.title),
            ("button", &self.button),
            ("group", &self.group),
            ("text", &self.text),
        ] {
            if !text.is_empty() {
                table.insert(name.into(), text.clone().into());
            }
        }
        if !self.modes.is_empty() {
            table.insert("modes".into(), self.modes.clone().into());
        }
        for (name, on) in [
            ("off", self.is_off),
            ("into_field", self.waits),
            ("stays", self.stays),
            ("new_line", self.new_line),
            ("clears_field", self.clears),
        ] {
            if on {
                table.insert(name.into(), true.into());
            }
        }
        table.into()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Set {
    pub name: String,
    pub macros: Vec<Macro>,
}

impl Set {
    /// Takes the macros of another set. Those that are there already are not doubled.
    pub fn take(&mut self, other: &Set, replaces: bool) -> usize {
        if replaces {
            self.macros = other.macros.clone();
            return self.macros.len();
        }
        let before = self.macros.len();
        for one in &other.macros {
            if self.macros.len() < MOST && !self.macros.contains(one) {
                self.macros.push(one.clone());
            }
        }
        self.macros.len() - before
    }

    fn read(table: &Table) -> Option<Self> {
        let name = short(table.get("name")?.as_str()?, NAME);
        let macros = table.get("macro").and_then(Value::as_array);
        let macros = macros.into_iter().flatten().filter_map(Value::as_table);
        Some(Self {
            name: if name.is_empty() {
                "Macros".into()
            } else {
                name
            },
            macros: macros.filter_map(Macro::read).take(MOST).collect(),
        })
    }

    fn write(&self) -> Value {
        let mut table = Table::new();
        table.insert("name".into(), self.name.clone().into());
        let macros: Vec<Value> = self.macros.iter().map(Macro::write).collect();
        table.insert("macro".into(), macros.into());
        table.into()
    }
}

/// All sets of a person, and the one in use.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sets {
    pub all: Vec<Set>,
    pub in_use: usize,
}

impl Sets {
    pub fn read(text: &str) -> Result<Self, String> {
        let table: Table = text
            .parse()
            .map_err(|_| "This is no file with macros".to_string())?;
        let sets = table.get("set").and_then(Value::as_array);
        let sets = sets.ok_or("This is no file with macros")?;
        if table.get("format").and_then(Value::as_integer) > Some(FORMAT) {
            return Err("These macros are from a newer version of the app".into());
        }
        let sets = sets.iter().filter_map(Value::as_table);
        let mut read = Self::default();
        for set in sets.filter_map(Set::read).take(SETS) {
            read.add(set);
        }
        if read.all.is_empty() {
            return Err("There is no set of macros in this file".into());
        }
        let used = table.get("in_use").and_then(Value::as_str);
        read.in_use = used.and_then(|u| read.place(u)).unwrap_or(0);
        Ok(read)
    }

    pub fn write(&self) -> String {
        let mut table = self.table();
        if let Some(set) = self.all.get(self.in_use) {
            table.insert("in_use".into(), set.name.clone().into());
        }
        format!(
            "{HEAD}{}",
            toml::to_string_pretty(&table).unwrap_or_default()
        )
    }

    /// The same for the other devices of a person, which each have their own choice of the set in use.
    pub fn for_others(&self) -> String {
        toml::to_string(&self.table()).unwrap_or_default()
    }

    fn table(&self) -> Table {
        let mut table = Table::new();
        table.insert("format".into(), FORMAT.into());
        let sets: Vec<Value> = self.all.iter().map(Set::write).collect();
        table.insert("set".into(), sets.into());
        table
    }

    /// The set with this name, however it is capitalised.
    pub fn place(&self, name: &str) -> Option<usize> {
        let same = |s: &Set| s.name.to_lowercase() == name.trim().to_lowercase();
        self.all.iter().position(same)
    }

    pub fn used(&self) -> &Set {
        static NONE: Set = Set {
            name: String::new(),
            macros: Vec::new(),
        };
        self.all.get(self.in_use).unwrap_or(&NONE)
    }

    pub fn used_mut(&mut self) -> Option<&mut Set> {
        self.all.get_mut(self.in_use)
    }

    /// A name that no other set has.
    fn free(&self, name: &str, but: Option<usize>) -> String {
        let name = match short(name, NAME) {
            name if name.is_empty() => "Macros".into(),
            name => name,
        };
        let is_free = |name: &String| self.place(name).is_none_or(|p| Some(p) == but);
        std::iter::once(name.clone())
            .chain((2..).map(|n| format!("{name} {n}")))
            .find(is_free)
            .expect("there is always a next number")
    }

    /// Puts a set behind the others and gives its place back.
    pub fn add(&mut self, mut set: Set) -> usize {
        set.name = self.free(&set.name, None);
        self.all.push(set);
        self.all.len() - 1
    }

    pub fn is_full(&self) -> bool {
        self.all.len() >= SETS
    }

    pub fn rename(&mut self, place: usize, name: &str) {
        let name = self.free(name, Some(place));
        if let Some(set) = self.all.get_mut(place) {
            set.name = name;
        }
    }

    pub fn remove(&mut self, place: usize) {
        if self.all.len() > 1 && place < self.all.len() {
            self.all.remove(place);
            if self.in_use > place || self.in_use == self.all.len() {
                self.in_use -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> Macro {
        Macro {
            title: "A title".into(),
            button: "Short".into(),
            group: "CQ".into(),
            text: "one \"two\"\nthree {call} \\ '''".into(),
            modes: vec!["PSK".into(), "CW".into()],
            is_off: true,
            waits: true,
            stays: true,
            new_line: true,
            clears: true,
        }
    }

    #[test]
    fn a_file_is_read_as_it_was_written() {
        let mut sets = Sets::default();
        for name in ["One", "one", "Two"] {
            sets.add(Set {
                name: name.into(),
                macros: vec![full(), Macro::new("Plain", "", "x")],
            });
        }
        sets.in_use = 2;
        let text = sets.write();
        assert!(text.contains("into_field = true"), "{text}");
        let read = Sets::read(&text).unwrap();
        assert_eq!(read, sets);
        assert_eq!(read.all[1].name, "one 2");
        assert_eq!(read.used().name, "Two");
    }

    #[test]
    fn a_damaged_file_is_not_taken() {
        for text in ["", "nonsense", "set = 3", "[[set]]\nx = 1", "format = 1"] {
            assert!(Sets::read(text).is_err(), "{text}");
        }
        let newer = "format = 2\n[[set]]\nname = \"x\"";
        assert!(Sets::read(newer).unwrap_err().contains("newer"));
        // What is not known is left out.
        let odd = "[[set]]\nname = \"x\"\n[[set.macro]]\ntitle = 3\ntext = \"a\\u0007b\\r\\nc\"\nfuture = 1\n[[set.macro]]";
        let read = Sets::read(odd).unwrap();
        assert_eq!(read.used().macros.len(), 1);
        assert_eq!(read.used().macros[0].text, "ab\nc");
    }

    #[test]
    fn a_set_takes_over_from_another() {
        let mut one = Set {
            name: "One".into(),
            macros: vec![Macro::new("a", "", "1"), Macro::new("b", "", "2")],
        };
        let two = Set {
            name: "Two".into(),
            macros: vec![Macro::new("b", "", "2"), Macro::new("c", "", "3")],
        };
        assert_eq!(one.take(&two, false), 1);
        assert_eq!(one.macros.len(), 3);
        assert_eq!(one.take(&two, true), 2);
        assert_eq!((one.macros, one.name.as_str()), (two.macros, "One"));
    }

    #[test]
    fn sets_have_different_names_and_one_stays() {
        let mut sets = Sets::default();
        sets.add(Set {
            name: "A".into(),
            ..Default::default()
        });
        sets.add(Set {
            name: "B".into(),
            ..Default::default()
        });
        sets.rename(1, "a");
        assert_eq!(sets.all[1].name, "a 2");
        sets.rename(1, "A 2");
        assert_eq!(sets.all[1].name, "A 2");
        sets.in_use = 1;
        sets.remove(0);
        assert_eq!((sets.in_use, sets.used().name.as_str()), (0, "A 2"));
        sets.remove(0);
        assert_eq!(sets.all.len(), 1);
    }

    #[test]
    fn a_macro_without_a_title_gets_one() {
        assert_eq!(Macro::new("", "", "CQ CQ").tidy().title, "CQ CQ");
        assert_eq!(Macro::default().tidy().title, "Macro");
        assert!(Macro::new("x", "", "").fits("PSK"));
        assert!(full().fits("psk") && !full().fits("RTTY"));
    }
}
