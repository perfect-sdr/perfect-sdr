// SPDX-License-Identifier: MPL-2.0

//! Filters, alarms and nodes as a TOML file that people can keep, change and give to others.
//!
//! ```toml
//! [[filters]]
//! title = "Asia on 20 m"
//! bands = ["20 m"]
//! continents = ["AS"]
//!
//! [[alarms]]
//! title = "New countries"
//! wants = "Country: Ever"
//! notify = true
//!
//! [[nodes]]
//! title = "Mine"
//! address = "node.example.org:7300"
//! ```
//!
//! Passwords are never in such a file. What cannot be read is left out and named.

use toml::{Table, Value};

use crate::order::Titled;
use crate::{BANDS, Filter, Kind, Members, Pattern, Program, Rule, Source, Wants, Ways};

const HEAD: &str = "# Filters, alarms and nodes for the DX cluster of Perfect SDR.\n\n";

/// A node that somebody has added.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct KeptNode {
    pub title: String,
    pub address: String,
    /// The name to sign in with, if it is not the callsign.
    pub user: String,
    /// The number behind the callsign, so that two programs can be on one node.
    pub ssid: Option<u8>,
    /// Another callsign than that of the settings.
    pub call: Option<String>,
    /// Whether it is connected too, beside the one that was chosen.
    pub on: bool,
}

impl Titled for KeptNode {
    fn title(&self) -> &str {
        &self.title
    }

    fn set_title(&mut self, title: String) {
        self.title = title;
    }
}

/// Everything in a file.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Kept {
    pub filters: Vec<Filter>,
    pub rules: Vec<Rule>,
    pub nodes: Vec<KeptNode>,
}

pub fn write(kept: &Kept) -> String {
    let mut all = Table::new();
    for (name, parts) in [
        ("filters", tables(&kept.filters, write_filter)),
        ("alarms", tables(&kept.rules, write_rule)),
        ("nodes", tables(&kept.nodes, write_node)),
    ] {
        if !parts.is_empty() {
            all.insert(name.into(), Value::Array(parts));
        }
    }
    format!("{HEAD}{all}")
}

/// Reads such a file, with a line in plain English for everything that was left out.
pub fn read(text: &str) -> (Kept, Vec<String>) {
    let mut problems = Vec::new();
    let mut kept = Kept::default();
    let mut all: Table = match text.parse() {
        Ok(all) => all,
        Err(e) => {
            let at = e.span().map_or(0, |s| s.start);
            let before = text.as_bytes().iter().take(at);
            let line = before.filter(|b| **b == b'\n').count() + 1;
            // Only the message, because the line itself could hold a secret.
            return (kept, vec![format!("Line {line}: {}", e.message())]);
        }
    };
    kept.filters = parts(&mut all, "filters", "Filter", &mut problems, read_filter);
    kept.rules = parts(&mut all, "alarms", "Alarm", &mut problems, read_rule);
    kept.nodes = parts(&mut all, "nodes", "Node", &mut problems, read_node);
    problems.extend(all.keys().map(|k| format!("\"{k}\" is not known")));
    (kept, problems)
}

fn tables<T>(all: &[T], write: fn(&T) -> Out) -> Vec<Value> {
    all.iter().map(|one| Value::Table(write(one).0)).collect()
}

/// A table that is written. What says nothing is not in it.
struct Out(Table);

impl Out {
    fn new(title: &str) -> Self {
        Self(Table::from_iter([("title".into(), title.into())]))
    }

    fn text(&mut self, name: &str, text: &str) {
        if !text.is_empty() {
            self.0.insert(name.into(), text.into());
        }
    }

    fn list(&mut self, name: &str, all: impl IntoIterator<Item = impl Into<Value>>) {
        let all: Vec<Value> = all.into_iter().map(Into::into).collect();
        if !all.is_empty() {
            self.0.insert(name.into(), all.into());
        }
    }

    fn number(&mut self, name: &str, number: Option<f64>) {
        let value = match number {
            None => return,
            Some(n) if n.fract() == 0.0 && n.abs() < 1e15 => Value::Integer(n as i64),
            Some(n) => Value::Float(n),
        };
        self.0.insert(name.into(), value);
    }

    fn yes(&mut self, name: &str, yes: bool) {
        if yes {
            self.0.insert(name.into(), true.into());
        }
    }
}

fn write_filter(filter: &Filter) -> Out {
    let mut out = Out::new(&filter.title);
    let bands = filter.bands.iter().filter_map(|b| BANDS.get(*b));
    out.list("bands", bands.map(|b| b.name));
    out.number("low_hz", filter.low);
    out.number("high_hz", filter.high);
    out.list("modes", filter.kinds.iter().map(|k| k.label()));
    out.list("sources", filter.sources.iter().map(|s| s.label()));
    out.list("programs", filter.programs.iter().map(|p| p.label()));
    out.number("age_seconds", filter.age);
    out.text("text", &filter.text);
    out.text("calls", filter.call.text());
    out.list("words", filter.words.clone());
    out.number("most", filter.most.map(|m| m as f64));
    out.text("wants", &filter.wants.to_string());
    out.yes("not_worked_here", filter.not_worked_here);
    out.text("members", &filter.members.to_string());
    out.list("continents", filter.continents.clone());
    out.list("countries", filter.countries.clone());
    out.list("by_continents", filter.by_continents.clone());
    out.list("by_countries", filter.by_countries.clone());
    out.list("by_cq_zones", filter.by_cq.iter().map(|z| i64::from(*z)));
    out.list("without", filter.without.clone());
    out.yes("no_doubtful", filter.no_doubtful);
    out
}

fn write_rule(rule: &Rule) -> Out {
    let mut out = Out::new(&rule.title);
    out.0.insert("on".into(), rule.on.into());
    out.text("calls", rule.calls.text());
    out.list("countries", rule.countries.clone());
    out.text("wants", &rule.wants.to_string());
    out.text("members", &rule.members.to_string());
    out.text("filter", &rule.filter);
    out.number("every_seconds", Some(rule.every));
    out.yes("not_in_log", rule.not_in_log);
    out.text("comment", &rule.comment);
    out.yes("notify", rule.ways.notify);
    out.text("sound", rule.ways.sound.as_deref().unwrap_or_default());
    out.yes("speak", rule.ways.speak);
    out.yes("mail", rule.ways.mail);
    out.yes("light", rule.ways.light);
    out.yes("network", rule.ways.network);
    out
}

fn write_node(node: &KeptNode) -> Out {
    let mut out = Out::new(&node.title);
    out.text("address", &node.address);
    out.text("user", &node.user);
    out.number("ssid", node.ssid.map(f64::from));
    out.text("call", node.call.as_deref().unwrap_or_default());
    out.yes("on", node.on);
    out
}

/// Reads all tables of a name and complains about what is left in them.
fn parts<T>(
    all: &mut Table,
    name: &str,
    label: &str,
    problems: &mut Vec<String>,
    read: fn(&mut In) -> Option<T>,
) -> Vec<T> {
    let list = match all.remove(name) {
        None => return Vec::new(),
        Some(Value::Array(list)) => list,
        Some(_) => {
            problems.push(format!("\"{name}\" is not a list of tables"));
            return Vec::new();
        }
    };
    let mut found = Vec::new();
    for (i, value) in list.into_iter().enumerate() {
        let Value::Table(table) = value else {
            problems.push(format!("{label} {}: not a table", i + 1));
            continue;
        };
        let mut part = In {
            table,
            problems: Vec::new(),
        };
        found.extend(read(&mut part));
        let unknown = part.table.keys().map(|k| format!("\"{k}\" is not known"));
        let problems_here = part.problems.into_iter().chain(unknown);
        problems.extend(problems_here.map(|p| format!("{label} {}: {p}", i + 1)));
    }
    found
}

/// A table that is read. What was read is taken out of it.
struct In {
    table: Table,
    problems: Vec<String>,
}

impl In {
    /// Takes a value if it is of the right kind.
    fn take<T>(&mut self, name: &str, what: &str, read: impl Fn(&Value) -> Option<T>) -> Option<T> {
        let value = self.table.remove(name)?;
        let found = read(&value);
        if found.is_none() {
            self.problems.push(format!("\"{name}\" is not {what}"));
        }
        found
    }

    fn text(&mut self, name: &str) -> String {
        let text = |v: &Value| Some(v.as_str()?.trim().to_string());
        self.take(name, "a text", text).unwrap_or_default()
    }

    /// Without a title nobody could choose it.
    fn title(&mut self) -> Option<String> {
        let title = self.text("title");
        if title.is_empty() {
            self.problems.push("It has no title".into());
            return None;
        }
        Some(title)
    }

    fn yes(&mut self, name: &str, otherwise: bool) -> bool {
        self.take(name, "true or false", Value::as_bool)
            .unwrap_or(otherwise)
    }

    /// Never less than zero.
    fn number(&mut self, name: &str) -> Option<f64> {
        let number = |v: &Value| v.as_float().or_else(|| Some(v.as_integer()? as f64));
        let good = |n: &f64| n.is_finite() && *n >= 0.0;
        self.take(name, "a number from zero on", |v| number(v).filter(good))
    }

    fn list<T>(&mut self, name: &str, read: impl Fn(&Value) -> Option<T>) -> Vec<T> {
        let list = |v: &Value| v.as_array().cloned();
        let list = self.take(name, "a list", list).unwrap_or_default();
        let mut found = Vec::new();
        for value in list {
            match read(&value) {
                Some(one) => found.push(one),
                None => (self.problems).push(format!("\"{name}\": {value} is not known")),
            }
        }
        found
    }

    fn texts(&mut self, name: &str) -> Vec<String> {
        self.list(name, |v| Some(v.as_str()?.trim().to_string()))
    }

    /// Those of a fixed choice, by their labels.
    fn labels<T: Copy>(&mut self, name: &str, all: &[T], label: fn(T) -> &'static str) -> Vec<T> {
        self.list(name, |v| {
            let text = v.as_str()?.trim();
            all.iter()
                .find(|t| label(**t).eq_ignore_ascii_case(text))
                .copied()
        })
    }

    fn pattern(&mut self, name: &str) -> Pattern {
        match Pattern::read(&self.text(name)) {
            Ok(pattern) => pattern,
            Err(e) => {
                self.problems.push(format!("\"{name}\": {e}"));
                Pattern::default()
            }
        }
    }

    fn set<T>(&mut self, name: &str, read: fn(&str) -> (T, Vec<String>)) -> T {
        let (set, unknown) = read(&self.text(name));
        let unknown = unknown
            .iter()
            .map(|u| format!("\"{name}\": \"{u}\" is not known"));
        self.problems.extend(unknown);
        set
    }
}

fn read_filter(part: &mut In) -> Option<Filter> {
    let bands: Vec<usize> = (0..BANDS.len()).collect();
    let small = |v: &Value| u8::try_from(v.as_integer()?).ok();
    let title = part.title();
    let filter = Filter {
        title: String::new(),
        bands: part.labels("bands", &bands, |b| BANDS[b].name),
        low: part.number("low_hz"),
        high: part.number("high_hz"),
        kinds: part.labels("modes", &Kind::ALL, Kind::label),
        sources: part.labels("sources", &Source::ALL, Source::label),
        programs: part.labels("programs", &Program::ALL, Program::label),
        age: part.number("age_seconds"),
        text: part.text("text"),
        call: part.pattern("calls"),
        words: part.texts("words"),
        most: part.number("most").map(|m| m as usize),
        wants: part.set("wants", Wants::read),
        not_worked_here: part.yes("not_worked_here", false),
        members: part.set("members", Members::read),
        continents: part.texts("continents"),
        countries: part.texts("countries"),
        by_continents: part.texts("by_continents"),
        by_countries: part.texts("by_countries"),
        by_cq: part.list("by_cq_zones", small),
        without: part.texts("without"),
        no_doubtful: part.yes("no_doubtful", false),
    };
    Some(Filter {
        title: title?,
        ..filter
    })
}

fn read_rule(part: &mut In) -> Option<Rule> {
    let usual = Rule::default();
    let title = part.title();
    let rule = Rule {
        title: String::new(),
        on: part.yes("on", usual.on),
        calls: part.pattern("calls"),
        countries: part.texts("countries"),
        wants: part.set("wants", Wants::read),
        members: part.set("members", Members::read),
        filter: part.text("filter"),
        every: part.number("every_seconds").unwrap_or(usual.every),
        not_in_log: part.yes("not_in_log", false),
        comment: part.text("comment"),
        ways: Ways {
            notify: part.yes("notify", false),
            sound: Some(part.text("sound")).filter(|s| !s.is_empty()),
            speak: part.yes("speak", false),
            mail: part.yes("mail", false),
            light: part.yes("light", false),
            network: part.yes("network", false),
        },
    };
    Some(Rule {
        title: title?,
        ..rule
    })
}

fn read_node(part: &mut In) -> Option<KeptNode> {
    let title = part.title();
    let ssid = |v: &Value| u8::try_from(v.as_integer()?).ok().filter(|s| *s < 100);
    let node = KeptNode {
        title: String::new(),
        address: part.text("address"),
        user: part.text("user"),
        ssid: part.take("ssid", "a number from 0 to 99", ssid),
        call: Some(part.text("call")).filter(|c| !c.is_empty()),
        on: part.yes("on", false),
    };
    if node.address.is_empty() {
        part.problems.push("It has no address".into());
        return None;
    }
    Some(KeptNode {
        title: title?,
        ..node
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Level, Member, Thing, ready};

    fn words(all: &[&str]) -> Vec<String> {
        all.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn everything_comes_back() {
        let wants = Wants::default()
            .with(Thing::CqZone, Level::Band)
            .with(Thing::Country, Level::Ever);
        let members = Members::default().with(Member::ClubLog).with(Member::Skcc);
        let filter = Filter {
            title: "All of \"it\"\n".trim().into(),
            bands: vec![0, 3],
            low: Some(14_025_000.5),
            high: Some(14.35e6),
            kinds: Kind::ALL.to_vec(),
            sources: Source::ALL.to_vec(),
            programs: Program::ALL.to_vec(),
            age: Some(900.0),
            text: "ä".into(),
            call: Pattern::read("/^Q\\d'\"/").unwrap(),
            words: words(&["up 2", "RTTY"]),
            most: Some(250),
            wants,
            not_worked_here: true,
            members,
            continents: words(&["AS"]),
            countries: words(&["JA", "3Y/B"]),
            by_continents: words(&["EU"]),
            by_countries: words(&["DL"]),
            by_cq: vec![14, 15],
            without: words(&["Q9*"]),
            no_doubtful: true,
        };
        let rule = Rule {
            title: "Wanted".into(),
            on: false,
            calls: Pattern::read("Q1ABC, 3Y*").unwrap(),
            countries: words(&["JA"]),
            wants,
            members,
            filter: "HF".into(),
            every: 600.0,
            not_in_log: true,
            comment: "Two\nlines".into(),
            ways: Ways {
                notify: true,
                sound: Some("Bell".into()),
                speak: true,
                mail: true,
                light: true,
                network: true,
            },
        };
        let node = KeptNode {
            title: "Mine".into(),
            address: "node.example.org:7300".into(),
            user: "Q1ABC".into(),
            ssid: Some(0),
            call: Some("Q1ABC".into()),
            on: true,
        };
        let small = KeptNode {
            title: "Small".into(),
            address: "127.0.0.1:7300".into(),
            ..KeptNode::default()
        };
        let quiet = Rule {
            title: "Quiet".into(),
            ways: Ways::default(),
            ..Rule::default()
        };
        let kept = Kept {
            filters: [ready(), vec![filter]].concat(),
            rules: vec![rule, quiet],
            nodes: vec![node, small],
        };
        let text = write(&kept);
        assert_eq!(read(&text), (kept, Vec::new()), "{text}");
        assert_eq!(read(&write(&Kept::default())), Default::default());
    }

    #[test]
    fn names_what_it_leaves_out() {
        let (kept, problems) = read(
            r#"
            colour = "red"
            nodes = [3, { title = "Here" }, { title = "A", address = "a:1", password = "hush", ssid = 300 }]
            [[filters]]
            title = "Mine"
            bands = ["20 M", "99 m", 5]
            age_seconds = -5
            calls = "/[/"
            wants = "Country: Ever, Moon: Ever"
            no_doubtful = "yes"
            [[filters]]
            text = "no title"
            [[alarms]]
            title = "Old"
            every_seconds = nan
            volume = 11
            "#,
        );
        let filter = &kept.filters[0];
        assert_eq!((kept.filters.len(), filter.bands.len()), (1, 1));
        assert_eq!(BANDS[filter.bands[0]].name, "20 m");
        assert!(filter.wants.has(Thing::Country, Level::Ever));
        assert_eq!((kept.rules.len(), kept.rules[0].every), (1, 1800.0));
        assert_eq!((kept.nodes.len(), kept.nodes[0].ssid), (1, None));
        let all = problems.join("\n");
        for part in [
            "\"colour\" is not known",
            "Filter 1: \"bands\": \"99 m\" is not known",
            "Filter 1: \"bands\": 5 is not known",
            "Filter 1: \"age_seconds\" is not a number",
            "Filter 1: \"calls\": The regular expression is wrong",
            "Filter 1: \"wants\": \"Moon: Ever\" is not known",
            "Filter 1: \"no_doubtful\" is not true or false",
            "Filter 2: It has no title",
            "Alarm 1: \"every_seconds\" is not a number",
            "Alarm 1: \"volume\" is not known",
            "Node 1: not a table",
            "Node 2: It has no address",
            "Node 3: \"password\" is not known",
            "Node 3: \"ssid\" is not a number from 0 to 99",
        ] {
            assert!(all.contains(part), "{part}\n\n{all}");
        }
        assert_eq!(problems.len(), 14, "{all}");
        assert!(!all.contains("hush"));
    }

    #[test]
    fn a_broken_file_is_no_trouble() {
        let (kept, problems) = read("[[nodes]]\ntitle = \"A\"\npassword = \"hush\" x\n");
        assert_eq!(kept, Kept::default());
        assert_eq!(problems.len(), 1);
        assert!(problems[0].starts_with("Line 3: "), "{problems:?}");
        assert!(!problems[0].contains("hush"));
        assert_eq!(
            read("filters = 5").1,
            ["\"filters\" is not a list of tables"]
        );
        assert_eq!(read(""), Default::default());
    }
}
