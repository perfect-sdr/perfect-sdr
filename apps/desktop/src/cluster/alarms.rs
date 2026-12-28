// SPDX-License-Identifier: MPL-2.0

//! Alarms for wanted stations: the list, the page that changes one, and what happens when one rings. How they are told
//! is in `ways.rs`.

use std::collections::HashMap;
use std::path::Path;

use perfect_sdr_cluster::order::{self, Titled};
use perfect_sdr_cluster::text::{self, Kept};
use perfect_sdr_cluster::{Level, Member, Pattern, Rule, Rung, Spot, Thing, Ways, read_line};

use super::parts::{Part, Press, Row};
use super::ways::{self, AlarmFile, Telling};
use crate::MOBILE;
use crate::records::FileWish;
use crate::screen::mhz;
use crate::station::*;
use crate::themes;
use crate::words::raw;

/// Empties the list when another node is chosen.
pub const CLEAR: &str = "Clear spots with another node";

/// The alarms on the screen itself, which no own alarm may be called.
pub const QUICK: [&str; 2] = ["Tell me about", "New countries"];

// The page of one alarm. What stands there belongs to the alarm that is open.
const TITLE: &str = "Alarm title";
const CALLS: &str = "Alarm callsigns";
const FIND_COUNTRY: &str = "Find a country";
const MINUTES: &str = "Alarm minutes";
const NOTE: &str = "Alarm note";
/// The named filter that has to let a spot through.
pub const EDIT_FILTER: &str = "Alarm filter";
pub const EDIT_SOUND: &str = "Sound of the alarm";
// The page with all of them.
const FIND: &str = "Find an alarm";
const LINE: &str = "Alarm test line";

/// None of them is a setting.
pub const TYPED: [&str; 9] = [
    TITLE,
    CALLS,
    FIND_COUNTRY,
    MINUTES,
    NOTE,
    EDIT_FILTER,
    EDIT_SOUND,
    FIND,
    LINE,
];
pub const TEXTS: [&str; 7] = [TITLE, CALLS, FIND_COUNTRY, MINUTES, NOTE, FIND, LINE];
pub const OPTIONS: [(&str, &str); 2] = [(EDIT_FILTER, ANY), (EDIT_SOUND, "Off")];

/// The ready filter that lets everything through.
const ANY: &str = "All";
/// More alarms at a time are told together.
const SEVERAL: usize = 3;
/// So many countries are offered while one is typed.
const OFFERED: usize = 12;

pub const HELP: &[(&str, &str)] = &[
    (
        TITLE,
        "The name of the alarm in the list. Every alarm has another one.",
    ),
    (
        CALLS,
        "Callsigns, parks, summits or islands with commas between them. A star stands for anything: 3Y* means all callsigns that begin with 3Y. A text between two slashes is a regular expression, such as /^Q[1-3]/.",
    ),
    (
        FIND_COUNTRY,
        "Type a part of the name or the prefix and press the country. The alarm rings for every station there.",
    ),
    (
        MINUTES,
        "The alarm does not ring again for the same station and band, or for the same news, before these minutes are over.",
    ),
    (NOTE, "Only for you."),
    (
        EDIT_FILTER,
        "The alarm only rings for spots that this filter lets through. The own filters are here too.",
    ),
    (EDIT_SOUND, "What is played when this alarm rings."),
    (FIND, "A part of the title, the callsigns or the note."),
    (
        LINE,
        "A line as a cluster sends it, such as DX de Q2XYZ: 14025.0 Q1ABC CW. Test says which alarms would ring for it and why. Nothing is told or noted.",
    ),
    (
        "New for the logbook",
        "Rings for what is not in your logbook yet: ever, on this band or in this kind of mode.",
    ),
    (
        "Only members",
        "Rings only for stations that belong to one of these. Without a choice it does not matter.",
    ),
    (
        "Not in the log",
        "Does not ring for a station that is in the logbook on this band and in this kind of mode.",
    ),
    (
        "How it tells you",
        "What happens when this alarm rings. The settings of sound, voice, e-mail, light and network count for all alarms.",
    ),
];

/// What belongs to the alarms beside the rules.
#[derive(Default)]
pub struct Alerts {
    pub telling: Telling,
    /// The option for silence as it was seen the last time.
    pub(super) silence: &'static str,
    /// The own alarm that is being changed.
    pub(super) open: Option<usize>,
    /// The one that was deleted last, and where it was.
    gone: Option<(usize, Rule)>,
    /// What the test of a line said, and whether something was wrong.
    tested: Option<(Vec<String>, bool)>,
    /// Callsigns that rang, with the bands and the last time.
    rang: HashMap<String, (Vec<&'static str>, f64)>,
}

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    match name {
        EDIT_FILTER => Some(Station::filter_names()),
        EDIT_SOUND => Some(ways::sounds()),
        _ => None,
    }
}

fn minutes(rule: &Rule) -> String {
    format!("{:.0}", rule.every / 60.0)
}

/// A few words about what an alarm rings for.
fn summary(rule: &Rule) -> String {
    let mut parts = Vec::new();
    if !rule.calls.is_empty() {
        parts.push(raw(rule.calls.text()).to_string());
    }
    if !rule.countries.is_empty() {
        parts.push(raw(rule.countries.join(" ")).to_string());
    }
    let mut things: Vec<_> = rule.wants.iter().map(|(t, _)| t.label()).collect();
    things.dedup();
    if !things.is_empty() {
        parts.push(format!("New: {}", things.join(", ")));
    }
    if parts.is_empty() {
        return "Nothing is chosen yet".into();
    }
    if !rule.comment.is_empty() {
        parts.push(raw(&rule.comment).to_string());
    }
    parts.join(", ")
}

impl Station {
    /// Tells about stations somebody waits for.
    pub(super) fn ring(&mut self, news: Vec<(Spot, Rung)>) {
        // One message about a station, in the ways of all its alarms.
        let mut all: Vec<(Spot, Vec<String>, Ways)> = Vec::new();
        for (spot, rung) in news {
            let rule = self.cluster.rules.all.get(rung.rule);
            let ways = rule.map(|r| r.ways.clone()).unwrap_or_default();
            let same = |s: &Spot| s.call == spot.call && s.frequency == spot.frequency;
            match all.iter_mut().find(|a| same(&a.0)) {
                Some((_, whys, known)) => {
                    whys.push(rung.why);
                    *known = both(known, &ways);
                }
                None => all.push((spot, vec![rung.why], ways)),
            }
        }
        for (spot, _, _) in &all {
            let rang = self.cluster.alerts.rang.entry(spot.call.clone());
            let rang = rang.or_default();
            if !rang.0.contains(&spot.band_name()) {
                rang.0.push(spot.band_name());
            }
            rang.1 = now();
        }
        if all.len() > SEVERAL {
            let calls: Vec<_> = all.iter().map(|a| a.0.call.as_str()).take(12).collect();
            let ways = all.iter().fold(Ways::default(), |w, a| both(&w, &a.2));
            let (title, text) = (format!("{} wanted stations", all.len()), calls.join(", "));
            return self.alert(&title, &text, &ways);
        }
        for (spot, whys, ways) in all {
            let title = format!("{} on {}", spot.call, spot.band_name());
            let text = self.alarm_text(&spot, whys);
            self.alert(&title, &text, &ways);
        }
    }

    fn alarm_text(&self, spot: &Spot, mut whys: Vec<String>) -> String {
        // What rang for the callsign needs no reason.
        whys.retain(|w| !w.starts_with(&spot.call));
        whys.dedup();
        let mut text = format!("{} MHz {}", mhz(spot.frequency), spot.mode);
        let country = self.spot_country(spot);
        if !country.is_empty() && !whys.iter().any(|w| w.ends_with(&country)) {
            text += &format!(", {country}");
        }
        let reference = spot.reference.as_ref().map(|r| r.1.clone());
        let text = [text.trim_end().to_string()].into_iter().chain(reference);
        let text = text.chain(whys).collect::<Vec<_>>().join(", ");
        format!("{text}, heard by {}", spot.spotter)
    }

    /// Tells something in the ways that were chosen for it.
    pub fn alert(&mut self, title: &str, text: &str, ways: &Ways) {
        self.tell_as("alarm", title, text, ways);
    }

    /// The same for other parts of the app, in the ways that are set for them. `kind` is one word for programs that get
    /// the alarm over the network, such as `ft8`.
    pub fn alert_about(&mut self, kind: &str, title: &str, text: &str) {
        let ways = self.quick_ways();
        self.tell_as(kind, title, text, &ways);
    }

    /// Shows how an alarm is told with what is set.
    pub fn test_alarm(&mut self) {
        self.alert_about("test", "Test of the alarms", "Q1ABC on 20 m");
    }

    /// Whether an alarm rang for this station on this band.
    pub fn has_rung(&self, spot: &Spot) -> bool {
        let rang = self.cluster.alerts.rang.get(&spot.call);
        rang.is_some_and(|r| r.0.contains(&spot.band_name()))
    }

    pub(super) fn follow_alerts(&mut self, now: f64) {
        self.follow_silence(now);
        self.apply_alarm(false);
        self.follow_ways(now);
        // The list of spots goes back one day.
        self.cluster.alerts.rang.retain(|_, r| now - r.1 < 86_400.0);
    }

    /// Before the app ends.
    pub fn close_alerts(&mut self) {
        self.apply_alarm(true);
        self.apply_node(true);
        self.end_ways();
    }

    pub fn alarm_count(&self) -> String {
        format!("{} on", self.cluster.rules.active())
    }

    // One alarm

    /// Opens an alarm to change it.
    pub fn open_alarm(&mut self, at: usize) {
        self.apply_alarm(true);
        let Some(rule) = self.cluster.kept.rules.get(at).cloned() else {
            return;
        };
        self.cluster.alerts.open = Some(at);
        self.show_alarm(&rule);
        self.texts.insert(FIND_COUNTRY, String::new());
        self.open_alarm_page();
    }

    /// Writes the alarm into the fields.
    fn show_alarm(&mut self, rule: &Rule) {
        for (name, text) in [
            (TITLE, rule.title.clone()),
            (CALLS, rule.calls.text().into()),
            (MINUTES, minutes(rule)),
            (NOTE, rule.comment.clone()),
        ] {
            self.texts.insert(name, text);
        }
        let filter = match rule.filter.as_str() {
            "" => ANY,
            title => themes::keep(title),
        };
        self.options.insert(EDIT_FILTER, filter);
        let sound = ways::sound_label(&rule.ways.sound);
        self.options.insert(EDIT_SOUND, sound);
    }

    /// Takes over what was typed and chosen for the alarm that is open. While somebody types it waits, unless it is
    /// needed at once.
    pub(super) fn apply_alarm(&mut self, at_once: bool) {
        let Some(at) = self.cluster.alerts.open else {
            return;
        };
        let typing = self.editing.is_some_and(|f| TYPED.contains(&f));
        if typing && !at_once {
            return;
        }
        let Some(old) = self.cluster.kept.rules.get(at) else {
            self.cluster.alerts.open = None;
            return;
        };
        let mut rule = old.clone();
        let title = self.text(TITLE).trim();
        if !title.is_empty() && title != rule.title {
            rule.title = title.into();
        }
        // What is wrong is said on the page, and the last right one stays.
        if self.text(CALLS).trim() != rule.calls.text()
            && let Ok(calls) = Pattern::read(self.text(CALLS))
        {
            rule.calls = calls;
        }
        if self.text(MINUTES).trim() != minutes(&rule)
            && let Some(time) = self.typed_minutes()
        {
            rule.every = time;
        }
        rule.comment = self.text(NOTE).trim().into();
        rule.filter = match self.option(EDIT_FILTER) {
            ANY => String::new(),
            title => title.into(),
        };
        rule.ways.sound = ways::sound_named(self.option(EDIT_SOUND));
        if rule != *old {
            self.put_alarm(at, rule);
        }
    }

    fn typed_minutes(&self) -> Option<f64> {
        let minutes: u32 = self.text(MINUTES).trim().parse().ok()?;
        (minutes <= 10_080).then_some(f64::from(minutes) * 60.0)
    }

    /// Puts an alarm in the place of another one. Its title becomes one that no other has.
    fn put_alarm(&mut self, at: usize, mut rule: Rule) {
        let rules = &mut self.cluster.kept.rules;
        let mut others: Vec<Rule> = rules.clone();
        others.remove(at);
        rule.title = free_title(others, &rule.title);
        rules[at] = rule.clone();
        self.write_kept();
        if self.cluster.alerts.open == Some(at) {
            self.texts.insert(TITLE, rule.title);
        }
    }

    /// Changes the alarm that is open.
    fn change_alarm(&mut self, change: impl FnOnce(&mut Rule)) {
        self.apply_alarm(true);
        let Some(at) = self.cluster.alerts.open else {
            return;
        };
        if let Some(rule) = self.cluster.kept.rules.get_mut(at) {
            change(rule);
            self.write_kept();
        }
    }

    // The list

    pub fn add_alarm(&mut self) {
        let rule = Rule {
            title: "New alarm".into(),
            ..Rule::default()
        };
        let at = self.insert_alarm(rule);
        self.open_alarm(at);
    }

    /// Adds an alarm at the end and says where that is.
    fn insert_alarm(&mut self, mut rule: Rule) -> usize {
        self.know_kept();
        rule.title = free_title(self.cluster.kept.rules.clone(), &rule.title);
        let at = order::add(&mut self.cluster.kept.rules, rule);
        self.write_kept();
        at
    }

    pub fn switch_alarm(&mut self, at: usize) {
        self.apply_alarm(true);
        if let Some(rule) = self.cluster.kept.rules.get_mut(at) {
            rule.on = !rule.on;
            self.write_kept();
        }
    }

    /// Puts a copy behind an alarm.
    pub fn copy_alarm(&mut self, at: usize) {
        self.apply_alarm(true);
        if order::copy(&mut self.cluster.kept.rules, at).is_some() {
            let open = &mut self.cluster.alerts.open;
            *open = open.map(|o| if o > at { o + 1 } else { o });
            self.write_kept();
        }
    }

    pub fn delete_alarm(&mut self, at: usize) {
        self.apply_alarm(true);
        self.cluster.alerts.open = None;
        if let Some(rule) = order::remove(&mut self.cluster.kept.rules, at) {
            self.cluster.alerts.gone = Some((at, rule));
            self.write_kept();
        }
    }

    fn bring_back(&mut self) {
        if let Some((at, rule)) = self.cluster.alerts.gone.take() {
            let last = self.insert_alarm(rule);
            let rules = &mut self.cluster.kept.rules;
            rules[at.min(last)..].rotate_right(1);
            self.write_kept();
        }
    }

    /// Moves an alarm one place and says where it is now.
    pub fn move_alarm(&mut self, at: usize, up: bool) -> usize {
        self.apply_alarm(true);
        let rules = &mut self.cluster.kept.rules;
        let now = match up {
            true => order::up(rules, at),
            false => order::down(rules, at),
        };
        let open = &mut self.cluster.alerts.open;
        *open = open.map(|o| match o {
            o if o == at => now,
            o if o == now => at,
            o => o,
        });
        self.write_kept();
        now
    }

    /// Puts an alarm in the place of another one, also on the page that is open.
    pub fn replace_alarm(&mut self, at: usize, rule: Rule) {
        self.apply_alarm(true);
        self.put_alarm(at, rule);
        if self.cluster.alerts.open == Some(at) {
            let rule = self.cluster.kept.rules[at].clone();
            self.show_alarm(&rule);
        }
    }

    /// Reads one alarm or several as they stand in the file. One with a title that is there already takes its place if
    /// `replace` says so.
    pub fn read_alarms(&mut self, text: &str, replace: bool) -> Result<Vec<String>, String> {
        self.know_kept();
        self.apply_alarm(true);
        let (kept, wrong) = text::read(text);
        if kept.rules.is_empty() {
            return Err(match wrong.is_empty() {
                true => "There is no alarm in it".into(),
                false => wrong.join(". "),
            });
        }
        let mut titles = Vec::new();
        for rule in kept.rules {
            let rules = &self.cluster.kept.rules;
            if rules.contains(&rule) {
                titles.push(rule.title);
                continue;
            }
            let same = rules.iter().position(|r| r.title == rule.title);
            let at = match same.filter(|_| replace) {
                Some(at) => {
                    self.replace_alarm(at, rule);
                    at
                }
                None => self.insert_alarm(rule),
            };
            titles.push(self.cluster.kept.rules[at].title.clone());
        }
        match wrong.is_empty() {
            true => Ok(titles),
            false => {
                self.say(format!("Not everything was read: {}", wrong.join(". ")));
                Ok(titles)
            }
        }
    }

    pub fn alarms_text(&mut self) -> String {
        self.know_kept();
        self.apply_alarm(true);
        text::write(&Kept {
            rules: self.cluster.kept.rules.clone(),
            ..Kept::default()
        })
    }

    pub fn save_alarms(&mut self, path: &Path) -> Result<(), String> {
        let text = self.alarms_text();
        std::fs::write(path, text).map_err(|e| format!("The alarms could not be saved: {e}"))
    }

    pub fn load_alarms(&mut self, path: &Path) -> Result<(), String> {
        /// A file with more is something else.
        const LARGEST: u64 = 4 << 20;
        let size = std::fs::metadata(path).map_or(0, |m| m.len());
        if size > LARGEST {
            return Err("This file is too large for alarms".into());
        }
        let text = std::fs::read_to_string(path);
        let text = text.map_err(|e| format!("The alarms could not be read: {e}"))?;
        let notice = self.notice.take();
        let count = self.read_alarms(&text, false)?.len();
        match self.notice.is_some() {
            true => {}
            false => {
                self.notice = notice;
                self.say(format!("{count} alarms loaded"));
            }
        }
        Ok(())
    }

    /// A file was chosen.
    pub fn use_alarm_file(&mut self, file: AlarmFile, path: &Path) {
        let done = match file {
            AlarmFile::Load => self.load_alarms(path),
            AlarmFile::Save => {
                let done = self.save_alarms(path);
                done.map(|()| self.say(format!("Saved: {}", path.display())))
            }
            AlarmFile::Sound => {
                let done = self.add_alarm_sound(path);
                done.map(|name| self.say(format!("The sound {name} is chosen")))
            }
        };
        self.or_say(done);
    }

    /// Opens a window of the system for one of the files.
    #[cfg(not(target_os = "ios"))]
    pub fn choose_alarm_file(&mut self, file: AlarmFile, cx: &mut gpui::Context<Self>) {
        use crate::files::{Folder, folder, free};
        /// The name of the file, unless another one is chosen.
        const FILE: &str = "alarms";
        let documents = folder(Folder::Documents).unwrap_or_default();
        let paths = match file {
            AlarmFile::Save => {
                // The window of the desktop starts in a folder that exists.
                let _ = std::fs::create_dir_all(&documents);
                let name = format!("{FILE}.toml");
                Err(cx.prompt_for_new_path(&documents, Some(&name)))
            }
            _ => Ok(cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(crate::words::t("Open")),
            })),
        };
        cx.spawn(async move |this, cx| {
            let path = match paths {
                Ok(paths) => paths
                    .await
                    .map(|p| p.map(|p| p.and_then(|p| p.into_iter().next()))),
                Err(path) => path.await,
            };
            let _ = this.update(cx, |this, cx| {
                match path {
                    Ok(Ok(Some(path))) => this.use_alarm_file(file, &path),
                    // Without such a window the file goes where the backups are.
                    Ok(Err(_)) if file == AlarmFile::Save => {
                        this.use_alarm_file(file, &free(&documents, FILE, "toml"));
                    }
                    Ok(Err(e)) => this.say(format!("No window to choose a file: {e}")),
                    _ => return,
                }
                cx.notify();
            });
        })
        .detach();
    }

    // The test

    /// Says which alarms would ring for a line of a cluster, and why.
    pub fn try_line(&mut self, line: &str) -> Result<Vec<(String, String)>, String> {
        self.apply_alarm(true);
        self.choose_rules();
        let line = line.trim();
        let whole = match line
            .get(..5)
            .is_some_and(|d| d.eq_ignore_ascii_case("DX de"))
        {
            true => line.to_string(),
            false => format!("DX de {line}"),
        };
        let now = now();
        let spot = read_line(&whole, now);
        let spot = spot.ok_or("This is no line such as DX de Q2XYZ: 14025.0 Q1ABC CW")?;
        let facts = self.facts_for_alarm(&spot);
        let rung = self.cluster.rules.test(&spot, &facts, &self.filters(), now);
        Ok(rung.into_iter().map(|r| (r.title, r.why)).collect())
    }

    pub fn try_typed_line(&mut self) {
        let line = self.text(LINE).to_string();
        self.cluster.alerts.tested = Some(match self.try_line(&line) {
            Err(e) => (vec![e], true),
            Ok(rung) if rung.is_empty() => (vec!["No alarm would ring".into()], false),
            Ok(rung) => {
                let words = |(title, why): (String, String)| match QUICK.contains(&&*title) {
                    true => format!("{title}: {why}"),
                    false => format!("{}: {why}", raw(title)),
                };
                (rung.into_iter().map(words).collect(), false)
            }
        });
    }

    // What is on the pages

    /// The buttons for silence, and what is silent now.
    pub fn silence_parts(&self) -> Vec<Part> {
        let mut parts: Vec<_> = self.silence_words().map(Part::wrong).into_iter().collect();
        parts.push(Part::Buttons(match self.is_silenced() {
            true => vec![
                Press::new("Turn alarms on again", |s| s.silence(ways::NOT_SILENT)).picture("bell"),
            ],
            false => vec![
                Press::new("Silence for 15 min", |s| s.silence("15 min")).picture("mute"),
                Press::new("For 1 h", |s| s.silence("1 h")),
                Press::new(ways::UNTIL_ON, |s| s.silence(ways::UNTIL_ON)),
            ],
        }));
        parts
    }

    /// The page with all alarms.
    pub fn alarm_parts(&self) -> Vec<Part> {
        let mut parts = self.silence_parts();
        parts.push(Part::Heading("Own alarms"));
        let mut buttons = vec![Press::new("Add an alarm", Self::add_alarm).picture("plus")];
        if let Some((_, rule)) = &self.cluster.alerts.gone {
            let label = format!("Bring back {}", raw(&rule.title));
            buttons.push(Press::new(label, Self::bring_back).id("bring back"));
        }
        parts.push(Part::Buttons(buttons));
        let all = &self.cluster.kept.rules;
        if all.len() > 5 {
            parts.push(Part::Field("Find", FIND, "Title, callsign, note"));
        }
        if all.is_empty() {
            parts.push(Part::words(
                "An alarm tells you about stations, countries or what is new for your logbook.",
            ));
        }
        let wanted = self.text(FIND).trim().to_lowercase();
        let fits = |r: &Rule| {
            let texts = [&r.title, r.calls.text(), &r.comment];
            texts.iter().any(|t| t.to_lowercase().contains(&wanted))
        };
        let shown = all.iter().enumerate().filter(|(_, r)| fits(r));
        parts.extend(shown.map(|(at, rule)| Part::Row(self.alarm_row(at, rule))));
        parts.push(Part::Heading("Test"));
        parts.push(Part::Field(
            "Line of a cluster",
            LINE,
            "DX de Q2XYZ: 14025.0 Q1ABC CW",
        ));
        parts.push(Part::Buttons(vec![
            Press::new("Test", Self::try_typed_line).id("test line"),
            Press::new("Clear", |s| {
                s.texts.insert(LINE, String::new());
                s.cluster.alerts.tested = None;
            })
            .id("clear test"),
        ]));
        if let Some((lines, wrong)) = &self.cluster.alerts.tested {
            let lines = lines.iter().map(|l| Part::Words(l.clone().into(), *wrong));
            parts.extend(lines);
        }
        parts.push(Part::Heading("For all alarms"));
        parts.push(Part::Buttons(vec![
            Press::new("Sound, voice, e-mail, light", |s| {
                s.open_settings(ways::PAGE)
            })
            .picture("dsp"),
            Press::new("Save to a file", |s| {
                s.file_wish = Some(FileWish::Alarms(AlarmFile::Save))
            })
            .picture("save"),
            Press::new("Load from a file", |s| {
                s.file_wish = Some(FileWish::Alarms(AlarmFile::Load))
            })
            .picture("folder"),
        ]));
        parts
    }

    fn alarm_row(&self, at: usize, rule: &Rule) -> Row {
        let title = raw(&rule.title);
        let deed = |name: &str, picture, act: fn(&mut Station, usize)| {
            Press::new(format!("{name} {title}"), move |s| act(s, at))
                .id(format!("{name} alarm {at}"))
                .picture(picture)
        };
        Row {
            id: format!("alarm {at}").into(),
            title: title.clone(),
            about: summary(rule).into(),
            chosen: false,
            switch: Some((
                format!("Alarm {title}").into(),
                rule.on,
                std::rc::Rc::new(move |s| s.switch_alarm(at)),
            )),
            open: std::rc::Rc::new(move |s| s.open_alarm(at)),
            buttons: vec![
                deed("Move up", "up", |s, at| _ = s.move_alarm(at, true)),
                deed("Move down", "down", |s, at| _ = s.move_alarm(at, false)),
                deed("Copy", "copy", Self::copy_alarm),
                deed("Delete", "trash", Self::delete_alarm),
            ],
        }
    }

    /// The page of the alarm that is open.
    pub fn alarm_editor(&self) -> Vec<Part> {
        let open = self.cluster.alerts.open;
        let Some((at, rule)) = open.and_then(|at| Some((at, self.cluster.kept.rules.get(at)?)))
        else {
            return vec![Part::words("This alarm is deleted.")];
        };
        let mut parts = vec![Part::Field("Title", TITLE, "New alarm")];
        let on = Press::new("This alarm is on", move |s| s.switch_alarm(at)).on(rule.on);
        parts.push(Part::Buttons(vec![on]));
        if rule.is_empty() {
            parts.push(Part::wrong(
                "It rings once callsigns, countries or something new are chosen.",
            ));
        }
        parts.push(Part::Heading("Rings for"));
        parts.push(Part::Field(
            "Callsigns, parks, summits, islands",
            CALLS,
            "Q1ABC, 3Y*, DE-0001",
        ));
        parts.push(match Pattern::read(self.text(CALLS)) {
            Err(e) => Part::wrong(e),
            Ok(_) => Part::words("Such as 3Y*, */MM or /^Q[1-3]/"),
        });
        self.country_parts(rule, &mut parts);
        parts.push(Part::Heading("New for the logbook"));
        parts.extend(Thing::ALL.map(|thing| {
            let cell = |level: Level| {
                let turn = move |r: &mut Rule| {
                    let on = !r.wants.has(thing, level);
                    r.wants.set(thing, level, on);
                };
                Press::new(level.label(), move |s| s.change_alarm(turn))
                    .id(format!("{} {}", thing.label(), level.label()))
                    .on(rule.wants.has(thing, level))
            };
            Part::Grid(thing.label(), Level::ALL.map(cell).into())
        }));
        parts.push(Part::Heading("But only"));
        let member = |member: Member| {
            let turn = move |r: &mut Rule| {
                let on = !r.members.has(member);
                r.members.set(member, on);
            };
            Press::new(member.label(), move |s| s.change_alarm(turn)).on(rule.members.has(member))
        };
        parts.push(Part::Grid("Only members", Member::ALL.map(member).into()));
        parts.push(Part::Choice("Filter", EDIT_FILTER));
        if !Self::filter_names().contains(&self.option(EDIT_FILTER)) {
            parts.push(Part::wrong(
                "This filter is gone, so the alarm does not ring.",
            ));
        }
        let log = Press::new("Not in the log", |s| {
            s.change_alarm(|r| r.not_in_log = !r.not_in_log)
        });
        parts.push(Part::Buttons(vec![log.on(rule.not_in_log)]));
        parts.push(Part::Field("Not again for so many minutes", MINUTES, "30"));
        if self.typed_minutes().is_none() {
            parts.push(Part::wrong("Enter a number of minutes, up to 10080."));
        }
        self.way_parts(rule, &mut parts);
        parts.push(Part::Heading("Alarm"));
        parts.push(Part::Field("Note", NOTE, "Only for you"));
        parts.push(Part::Buttons(vec![
            Press::new("Move up", move |s| _ = s.move_alarm(at, true)).picture("up"),
            Press::new("Move down", move |s| _ = s.move_alarm(at, false)).picture("down"),
            Press::new("Copy", move |s| {
                s.copy_alarm(at);
                s.open_alarm(at + 1);
            })
            .picture("copy"),
            Press::new("Delete", move |s| {
                s.delete_alarm(at);
                s.close_alarm_page();
            })
            .picture("trash"),
        ]));
        parts
    }

    fn country_parts(&self, rule: &Rule, parts: &mut Vec<Part>) {
        let countries = self.countries();
        let all = countries.entities();
        let turn = |prefix: &str, label: String, on: bool| {
            let prefix = prefix.to_string();
            let act = move |s: &mut Station| {
                let prefix = prefix.clone();
                s.change_alarm(move |r| match r.countries.contains(&prefix) {
                    true => r.countries.retain(|c| *c != prefix),
                    false => r.countries.push(prefix),
                });
            };
            Press::new(raw(label), act).on(on)
        };
        let chosen = rule.countries.iter().map(|prefix| {
            let entity = all.iter().find(|e| e.prefix.eq_ignore_ascii_case(prefix));
            let name = entity.map_or("", |e| e.name.as_str());
            turn(prefix, format!("{name} {prefix}").trim().into(), true)
        });
        let chosen: Vec<_> = chosen.collect();
        if !chosen.is_empty() {
            parts.push(Part::Buttons(chosen));
        }
        parts.push(Part::Field("Add a country", FIND_COUNTRY, "Name or prefix"));
        let typed = self.text(FIND_COUNTRY).trim().to_lowercase();
        if typed.is_empty() {
            return;
        }
        // Whose name or prefix begins like that comes first.
        let rank = |e: &perfect_sdr_entity::Entity| {
            let (name, prefix) = (e.name.to_lowercase(), e.prefix.to_lowercase());
            let ranks = [
                prefix == typed,
                name.starts_with(&typed),
                prefix.starts_with(&typed),
                name.contains(&typed),
            ];
            ranks.iter().position(|r| *r)
        };
        let mut found: Vec<_> = all.iter().filter_map(|e| Some((rank(e)?, e))).collect();
        found.retain(|(_, e)| !rule.countries.contains(&e.prefix));
        found.sort_by_key(|(rank, e)| (*rank, &e.name));
        if found.is_empty() {
            return parts.push(Part::words("No other country has this name."));
        }
        let offered = found.into_iter().take(OFFERED);
        let offered =
            offered.map(|(_, e)| turn(&e.prefix, format!("{} {}", e.name, e.prefix), false));
        parts.push(Part::Buttons(offered.collect()));
    }

    fn way_parts(&self, rule: &Rule, parts: &mut Vec<Part>) {
        type Way = (&'static str, fn(&mut Ways) -> &mut bool);
        let ways: [Way; 5] = [
            ("Message", |w| &mut w.notify),
            ("Voice", |w| &mut w.speak),
            ("E-mail", |w| &mut w.mail),
            ("Light", |w| &mut w.light),
            ("Network", |w| &mut w.network),
        ];
        let ways = ways.into_iter().filter(|w| !MOBILE || w.0 != "Light");
        let cells = ways.map(|(label, of)| {
            let on = *of(&mut rule.ways.clone());
            let turn = move |r: &mut Rule| {
                let way = of(&mut r.ways);
                *way = !*way;
            };
            Press::new(label, move |s| s.change_alarm(turn))
                .id(format!("way {label}"))
                .on(on)
        });
        parts.push(Part::Heading("How it tells you"));
        parts.push(Part::Buttons(cells.collect()));
        parts.push(Part::Choice("Sound", EDIT_SOUND));
        parts.push(Part::Buttons(vec![
            Press::new("Hear the sound", |s| s.hear_sound(EDIT_SOUND)).picture("play"),
            Press::new("Own WAV file", Self::choose_sound).picture("folder"),
            Press::new("Settings", |s| s.open_settings(ways::PAGE))
                .id("ways settings")
                .picture("dsp"),
        ]));
    }
}

/// Everything that is chosen in one of the two. Of two sounds the first is played.
fn both(one: &Ways, other: &Ways) -> Ways {
    Ways {
        notify: one.notify || other.notify,
        sound: one.sound.clone().or(other.sound.clone()),
        speak: one.speak || other.speak,
        mail: one.mail || other.mail,
        light: one.light || other.light,
        network: one.network || other.network,
    }
}

/// The title, or the same with a number if another alarm has it.
fn free_title(mut others: Vec<Rule>, title: &str) -> String {
    let quick = QUICK.map(|title| Rule {
        title: title.into(),
        ..Rule::default()
    });
    others.extend(quick);
    let rule = Rule {
        title: title.into(),
        ..Rule::default()
    };
    let at = order::add(&mut others, rule);
    others[at].title().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_two_alarms_have_the_same_title() {
        let own = |title: &str| Rule {
            title: title.into(),
            ..Rule::default()
        };
        assert_eq!(free_title(vec![own("DX")], "DX"), "DX 2");
        assert_eq!(free_title(vec![own("DX")], "Other"), "Other");
        assert_eq!(free_title(Vec::new(), QUICK[1]), "New countries 2");
    }

    #[test]
    fn tells_in_all_ways_at_once() {
        let sound = |name: &str| Ways {
            sound: Some(name.into()),
            ..Ways::default()
        };
        let mail = Ways {
            mail: true,
            ..Ways::default()
        };
        let all = both(&both(&mail, &sound("Bell")), &sound("Soft"));
        assert!(all.mail && !all.notify);
        assert_eq!(all.sound.as_deref(), Some("Bell"));
    }
}
