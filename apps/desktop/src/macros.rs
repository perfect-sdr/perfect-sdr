// SPDX-License-Identifier: MPL-2.0

//! Macros: texts that are ready to be sent with one press, in sets that a person makes.
//!
//! `macros/set.rs` has the sets and their file, `macros/shipped.rs` those that come with the app, `macros/fields.rs`
//! what is filled in, `macros/run.rs` sends them and does what stands in them, `macros/radio.rs` the commands for the
//! transceiver, `macros/import.rs` reads files, `macros/manager.rs` is the window in which they are changed, and
//! `macros/command.rs` what other programs can do with them.

mod command;
pub mod fields;
mod import;
mod manager;
mod radio;
pub mod run;
mod set;
mod shipped;

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    AnyElement, Context, Div, Keystroke, MouseButton, MouseDownEvent, SharedString, Stateful,
    canvas, div, point, px, rgb,
};
use perfect_sdr_engine::{DigitalMode, DigitalWork};

pub use command::{ABOUT_TOOL, ARGUMENTS};
pub use run::Opening;
use set::{Macro, Sets};

use crate::config;
use crate::dialogs::Item;
use crate::files::{self, Folder};
use crate::station::*;
use crate::theme::*;
use crate::themes::keep;
use crate::words::prelude::*;
use crate::words::raw;

pub const PAGE: &str = "Macros";
/// How they are shown below the waterfall.
pub const VIEW: &str = "Macro buttons";
pub const VIEWS: &[&str] = &["Automatic", BUTTONS, LISTS, ALL];
const BUTTONS: &str = "Every macro";
pub const LISTS: &str = "A list for each group";
pub const ALL: &str = "Sorted by group";
pub const OPTIONS: [(&str, &str); 1] = [(VIEW, VIEWS[0])];
/// The list of the sets.
const SET: &str = "Macro set";
/// Begins the names of the lists with the macros of a group.
const GROUP: &str = "Macros of ";
/// What a macro without a group belongs to.
const OTHERS: &str = "Others";

/// The fields in which a macro and the name of a set are changed.
pub const TITLE: &str = "Macro title";
pub const BUTTON: &str = "Macro button title";
pub const GROUP_NAME: &str = "Macro group";
pub const WORDS: &str = "Macro text";
pub const SET_NAME: &str = "Name of the macro set";
/// They are only typed into.
pub const TYPED: [&str; 5] = [TITLE, BUTTON, GROUP_NAME, WORDS, SET_NAME];

/// Notes in the settings that texts of an earlier version became a set, and that no other device was asked since.
const NOT_SHARED: &str = "Ready texts taken over";

/// The keys F1 to F12, and the same with Shift.
pub const KEYS: usize = 24;
/// From so many on a phone shows lists.
const MANY: usize = 8;

pub const HELP: &[(&str, &str)] = &[
    (
        PAGE,
        "Texts that are sent with one press, in Morse code and in the digital modes. The buttons are where you write, and F1 to F12 press the first twelve, with Shift the next twelve. The right mouse button or a long press on a button changes it. A sign behind the name says: … goes only into the field, » the signal goes on afterwards, ¶ begins a new line, × empties the field first, ∞ is sent again and again.",
    ),
    (
        VIEW,
        "Every macro as a button, a button with a list for each group, or all of them sorted by their groups. Automatic shows buttons, and lists on a phone if there are many.",
    ),
    (
        SET,
        "A set is for one occasion, such as a contest. Choose the one in use beside the buttons. A set can be saved to a file for others, and files with macros can be loaded, also XML files of Ham Radio Deluxe.",
    ),
    (
        WORDS,
        "Words in braces are filled in when the macro is sent, press them below to insert them. Tags such as <my:callsign> work too. Some do something, when the text reaches them in a digital mode, and at the end of the transmission in Morse code. {log} saves the contact and {repeat:15} sends the macro again after 15 seconds, until you press Stop or begin to type. {file:weather.txt} takes a text from a file, by its whole path or from the folder Perfect SDR in your documents. What stands before the first word is done before it is sent. A line such as Radio: with nothing to fill in is left out.",
    ),
    (
        "Macro transceiver",
        "Commands for the transceiver stand in lines of their own between {{radio and }}: press Tuner, set AF gain = 30, mode USB-D, filter 500, center-on 1500, center-off, command with something from the manual of the radio, or macro with the name of a transceiver macro. A line that begins with # is a remark. Record writes down what you change at the transceiver.",
    ),
    (
        "Macro options",
        "Off means that the macro stays in the set without a button. Only into the field lets you change the text before it is sent. Signal goes on keeps you on the air after the text, until you stop it. The modes in which a macro is shown can be chosen, without a choice it is in all.",
    ),
    (
        fields::FIRST_NAME,
        "The word {name} in a macro is only the first name of the other station. {firstname} always is.",
    ),
    (
        fields::NUMBER,
        "The word {number} in a macro, while no contest is running. {next} and {previous} change it. In a contest the number follows from the logbook.",
    ),
];

/// Short descriptions in the settings.
pub const ABOUT: &[(&str, &str)] = &[
    (PAGE, "Texts to send with one press"),
    (VIEW, "Where you write"),
    (fields::FIRST_NAME, "For {name} in macros"),
    (fields::NUMBER, "For {number} in macros"),
];

/// The part of the settings for digital modes about them.
pub fn settings() -> Vec<(&'static str, Item)> {
    let open = Item::State(Station::macro_words, |_| {
        Some(("Change", Station::open_macros))
    });
    let about = fields::ABOUT.map(|(name, _, example)| (name, Item::Text(example)));
    let mut all = vec![
        ("Texts to send with one press", Item::Heading),
        (PAGE, open),
        (VIEW, Item::Options),
        (fields::FIRST_NAME, Item::Check),
        (fields::NUMBER, Item::Text("1")),
        ("About you, for macros", Item::Heading),
    ];
    all.extend(about);
    all
}

/// All settings of the macros that are texts, with what they are at the start.
pub fn texts() -> impl Iterator<Item = (&'static str, String)> {
    let typed = TYPED.into_iter().map(|t| (t, String::new()));
    fields::texts().chain(typed)
}

/// What a row of a list does.
pub type Deed = Rc<dyn Fn(&mut Station)>;

/// What is changed about a macro, before it is saved.
struct Draft {
    /// Its place in the set. `None`: a new one.
    place: Option<usize>,
    one: Macro,
}

#[derive(Default)]
pub struct Macros {
    sets: Sets,
    /// The macro that is chosen in the window.
    selected: usize,
    draft: Option<Draft>,
    /// What was deleted last, and where it stood.
    gone: Option<(usize, Macro)>,
    /// The part of the fields that is shown.
    part: usize,
    /// The other sets are shown, to take something from them.
    takes: bool,
    run: Option<run::Run>,
    again: Option<run::Again>,
    opening: Opening,
    /// A receiver and where its dial was before the signal was centered.
    centered: Option<(u64, f64)>,
    /// What was changed at the transceiver since the recording began.
    recorded: Option<Vec<String>>,
    /// Sets of this device that the other ones do not have yet.
    waiting: Vec<set::Set>,
}

/// Whether there are words in a text that do something, such as `{log}`.
pub fn does_something(text: &str) -> bool {
    let does = |token: &fields::Token| match token {
        fields::Token::Text(_) => false,
        fields::Token::Radio(_) => true,
        fields::Token::Field(name, _) => {
            fields::find(name).is_some_and(|f| f.kind == fields::Kind::Does)
        }
    };
    fields::tokens(text).is_ok_and(|all| all.iter().any(does))
}

/// A text that was typed, as a macro without options.
pub fn typed(text: &str) -> Macro {
    Macro::new("", "", text)
}

/// The macro that a key presses, from 0.
pub fn key_number(key: &Keystroke) -> Option<usize> {
    let held = &key.modifiers;
    let number: usize = key.key.strip_prefix('f')?.parse().ok()?;
    if held.control || held.alt || held.platform || !(1..=KEYS / 2).contains(&number) {
        return None;
    }
    Some(number - 1 + if held.shift { KEYS / 2 } else { 0 })
}

/// The key for the macro with this number.
fn key_words(number: usize) -> String {
    match number {
        n if n < KEYS / 2 => format!("F{}", n + 1),
        n if n < KEYS => format!("Shift F{}", n + 1 - KEYS / 2),
        _ => String::new(),
    }
}

/// What a macro can be limited to.
fn families() -> Vec<&'static str> {
    let mut all = vec!["CW"];
    for mode in DigitalMode::all() {
        if !all.contains(&mode.family()) {
            all.push(mode.family());
        }
    }
    all.push("Packet");
    all
}

impl Macro {
    fn group_name(&self) -> &str {
        if self.group.is_empty() {
            OTHERS
        } else {
            &self.group
        }
    }

    /// Short signs for how it is sent, and the same in words.
    fn signs(&self) -> (String, String) {
        let repeats = self.text.contains("{repeat") || self.text.contains("<repeat");
        let all = [
            (self.waits, '…', "only into the field"),
            (self.stays, '»', "signal goes on"),
            (self.new_line, '¶', "on a new line"),
            (self.clears, '×', "empties the field"),
            (repeats, '∞', "again and again"),
        ];
        let on = all.iter().filter(|a| a.0);
        let words: Vec<&str> = on.clone().map(|a| a.2).collect();
        (on.map(|a| a.1).collect(), words.join(", "))
    }
}

fn path() -> Option<PathBuf> {
    Some(config::folder()?.join("macros.toml"))
}

/// So many macros are buttons below a talk, and the list with the others.
const QUICK_TEXTS: usize = 5;
const MORE_TEXTS: &str = "More texts";

impl Station {
    /// Reads the macros at the start, after the settings.
    pub fn load_macros(&mut self) {
        let text = path().and_then(|p| std::fs::read_to_string(p).ok());
        let read = text.as_deref().map(Sets::read);
        if let Some(Ok(sets)) = read {
            self.macros.sets = sets;
            self.config.macros = self.macros.sets.for_others();
            return;
        }
        if let (Some(Err(e)), Some(path)) = (read, path()) {
            let _ = std::fs::rename(&path, path.with_extension("toml.damaged"));
            self.complain("settings", format!("The macros could not be read: {e}"));
        }
        self.macros.sets = shipped::first(&self.config.set);
        // What was never changed is not written, so that a later version can bring better ones.
        if self.macros.sets != shipped::shipped() {
            self.config.set.insert(NOT_SHARED.into(), "true".into());
            self.keep_macros();
        }
    }

    /// Writes the macros down after a change.
    fn keep_macros(&mut self) {
        let sets = &self.macros.sets;
        self.config.macros = sets.for_others();
        let text = sets.write();
        let done = path()
            .ok_or("there is no home folder".to_string())
            .and_then(|p| {
                perfect_sdr_logbook::write_safely(&p, text.as_bytes()).map_err(|e| e.to_string())
            });
        if let Err(e) = done {
            self.complain("settings", format!("The macros could not be saved: {e}"));
        }
        // The other devices get them with the settings.
        self.unsaved = true;
    }

    /// Takes the sets of another device; `None` are those that come with the app.
    pub fn use_macros(&mut self, text: Option<&str>) {
        let sets = match text {
            Some(text) => Sets::read(text),
            None => Ok(shipped::shipped()),
        };
        // From a newer version. This device goes on with what it has.
        let Ok(mut sets) = sets else { return };
        if self.config.set.remove(NOT_SHARED).is_some() {
            // The texts of the earlier version on this device are not lost because another one was first.
            let mine = self.macros.sets.used().clone();
            if sets.all.iter().all(|s| s.macros != mine.macros) {
                self.macros.waiting.push(mine);
            }
        }
        let name = &self.macros.sets.used().name;
        sets.in_use = sets.place(name).unwrap_or(sets.in_use);
        self.macros.sets = sets;
        self.macros.draft = None;
        self.macros.selected = 0;
        self.keep_macros();
    }

    /// Goes on with what a macro does, and with what waits for the next moment. Runs with every tick.
    pub fn follow_macros(&mut self) {
        for set in std::mem::take(&mut self.macros.waiting) {
            self.macros.sets.in_use = self.macros.sets.add(set);
            self.keep_macros();
        }
        self.follow_macro_run();
    }

    /// The family of the mode in which is sent now.
    fn macro_family(&self) -> &'static str {
        if self.mode_to_send() == "CW" {
            return "CW";
        }
        match self.digital_work() {
            DigitalWork::Packets(_) => "Packet",
            _ => DigitalMode::from_label(self.option(crate::digital::MODE))
                .map_or("", DigitalMode::family),
        }
    }

    /// The macros for the mode: their number for the keys, and their place in the set.
    fn macros_shown(&self) -> Vec<(usize, usize)> {
        let family = self.macro_family();
        let all = self.macros.sets.used().macros.iter().enumerate();
        let on = all.filter(|(_, m)| !m.is_off && m.fits(family));
        on.enumerate()
            // An empty one keeps its number and has no button.
            .filter(|(_, (_, m))| !m.text.trim().is_empty())
            .map(|(number, (place, _))| (number, place))
            .collect()
    }

    fn macro_at(&self, number: usize) -> Option<&Macro> {
        let (_, place) = self.macros_shown().into_iter().find(|m| m.0 == number)?;
        self.macros.sets.used().macros.get(place)
    }

    /// The numbers and names on the buttons.
    pub fn macro_names(&self) -> Vec<(usize, String)> {
        let set = self.macros.sets.used();
        let all = self.macros_shown().into_iter();
        all.map(|(number, place)| (number, set.macros[place].label().to_string()))
            .collect()
    }

    pub fn has_macro(&self, number: usize) -> bool {
        self.macro_at(number).is_some()
    }

    /// The button of a macro. `chip` makes one in the style of the screen.
    fn macro_button(
        &self,
        (number, place): (usize, usize),
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let one = &self.macros.sets.used().macros[place];
        let (signs, words) = one.signs();
        let key = match phone() || number >= KEYS / 2 {
            true => String::new(),
            false => format!("{} ", key_words(number)),
        };
        let name = match words.is_empty() {
            true => raw(one.label()),
            false => format!("{}, {words}", raw(one.label())).into(),
        };
        chip(keep(&format!("macro {place}")), "", false)
            .relative()
            .named(name)
            .child(raw(format!("{key}{}", one.label())))
            .when(!signs.is_empty(), |d| {
                d.child(dim(raw(format!(" {signs}"))).ml(px(3.0)))
            })
            .on_click(Self::act(cx, move |s| s.press_macro(number)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, _: &MouseDownEvent, _, cx| {
                    s.change_macro(place);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(Self::long_press(cx, move |s, _| s.change_macro(place)))
    }

    /// A button that opens a list, see [`Self::macro_list`].
    fn macro_opener(
        &self,
        name: &'static str,
        label: &str,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let places = self.places.clone();
        chip(name, "", false)
            .relative()
            .child(match label == name {
                // A name of ours, not one that somebody gave.
                true => format!("{label} ▾"),
                false => format!("{} ▾", raw(label)),
            })
            .child(
                canvas(
                    move |bounds, _, _| {
                        places.borrow_mut().insert(Place::Opener(name), bounds);
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .on_click(Self::act(cx, move |s| {
                let place = s.places.borrow().get(&Place::Opener(name)).copied();
                s.popup = place.map(|p| Popup {
                    name,
                    position: point(p.left(), p.bottom() + px(4.0)),
                });
            }))
    }

    /// What a list of this name has in it, if it is one for macros: a label, whether it is chosen, and what it does.
    pub fn macro_list(&self, name: &str) -> Option<Vec<(SharedString, bool, Deed)>> {
        if name == SET {
            let sets = self.macros.sets.all.iter().enumerate();
            let sets = sets.map(|(i, set)| {
                let run: Deed = Rc::new(move |s| s.use_macro_set(i));
                (raw(&set.name), i == self.macros.sets.in_use, run)
            });
            let more: Deed = Rc::new(Self::open_macros);
            return Some(
                sets.chain([("Change macros".into(), false, more)])
                    .collect(),
            );
        }
        if name == MORE_TEXTS {
            let all = self.macros_shown().into_iter().skip(QUICK_TEXTS);
            let more: Deed = Rc::new(Self::open_macros);
            let change = ("Change macros".into(), false, more);
            return Some(all.map(|m| self.macro_choice(m)).chain([change]).collect());
        }
        let group = name.strip_prefix(GROUP)?;
        let set = self.macros.sets.used();
        let all = self.macros_shown().into_iter();
        let all = all.filter(|(_, place)| set.macros[*place].group_name() == group);
        Some(all.map(|m| self.macro_choice(m)).collect())
    }

    /// One macro as an entry of a list.
    fn macro_choice(&self, (number, place): (usize, usize)) -> (SharedString, bool, Deed) {
        let one = &self.macros.sets.used().macros[place];
        let key = if phone() {
            String::new()
        } else {
            key_words(number)
        };
        let label = format!("{}  {} {}", one.title, one.signs().0, key);
        let run: Deed = Rc::new(move |s| s.press_macro(number));
        (raw(label.trim_end()), false, run)
    }

    /// The first macros as buttons and a list with the others, for the place below a talk. Whoever chose how the macros
    /// look gets them that way.
    pub fn quick_texts(
        &self,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if matches!(self.option(VIEW), BUTTONS | LISTS | ALL) {
            return self.macro_row(chip, cx);
        }
        let set = (self.macros.sets.all.len() > 1)
            .then(|| self.macro_opener(SET, &self.macros.sets.used().name, chip, cx));
        let mut all = Vec::new();
        for one in self.macros_shown().into_iter().take(QUICK_TEXTS) {
            all.push(self.macro_button(one, chip, cx));
        }
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(tight(8.0)))
                .children(self.macro_alerts(chip, cx))
                .children(all)
                .child(self.macro_opener(MORE_TEXTS, MORE_TEXTS, chip, cx))
                .children(set),
        )
    }

    /// Buttons that end something a macro does for a while.
    fn macro_alerts(
        &self,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let waits = self.macro_waits().map(|seconds| {
            let label = format!("Again in {seconds} s, stop");
            chip("stop repeating", "", false)
                .bg(rgb(hue().transmit))
                .text_color(rgb(ON_RED))
                .child(SharedString::from(label))
                .on_click(Self::act(cx, Self::halt_macro))
        });
        let records = self.is_recording_radio().then(|| {
            chip(
                "stop recording commands",
                "Commands are recorded, stop",
                true,
            )
            .on_click(Self::act(cx, Self::stop_recording_radio))
        });
        waits.into_iter().chain(records).collect()
    }

    /// The groups in the order in which they are first used.
    fn macro_groups(&self) -> Vec<&str> {
        let set = self.macros.sets.used();
        let mut groups = Vec::new();
        for (_, place) in self.macros_shown() {
            let group = set.macros[place].group_name();
            if !groups.contains(&group) {
                groups.push(group);
            }
        }
        groups
    }

    /// The buttons of the macros that fit to the mode, the choice of the set, and the way to change them. `chip` makes a
    /// button in the style of the screen.
    pub fn macro_row(
        &self,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let shown = self.macros_shown();
        let view = match self.option(VIEW) {
            BUTTONS => BUTTONS,
            LISTS => LISTS,
            ALL => ALL,
            _ if phone() && shown.len() > MANY => LISTS,
            _ => BUTTONS,
        };
        let row = || {
            let row = div().flex().flex_wrap().items_center();
            row.gap(px(tight(8.0)))
        };
        let set = (self.macros.sets.all.len() > 1)
            .then(|| self.macro_opener(SET, &self.macros.sets.used().name, chip, cx));
        let edit = chip("edit macros", "Edit", false).on_click(Self::act(cx, Self::open_macros));
        let first = row().children(self.macro_alerts(chip, cx));
        Some(match view {
            LISTS => {
                let mut lists = Vec::new();
                for group in self.macro_groups() {
                    let name = keep(&format!("{GROUP}{group}"));
                    lists.push(self.macro_opener(name, group, chip, cx));
                }
                first.children(set).children(lists).child(edit)
            }
            ALL => {
                let mut groups = Vec::new();
                for group in self.macro_groups() {
                    let of = |m: &&(usize, usize)| {
                        self.macros.sets.used().macros[m.1].group_name() == group
                    };
                    let mut all: Vec<AnyElement> = Vec::new();
                    for one in shown.iter().filter(of) {
                        all.push(self.macro_button(*one, chip, cx).into_any_element());
                    }
                    let name = div().flex_none().w(px(wide(84.0))).truncate();
                    let name = name.text_color(rgb(hue().text_dim)).child(raw(group));
                    groups.push(row().child(name).children(all));
                }
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tight(6.0)))
                    .child(first.children(set).child(edit))
                    .children(groups)
            }
            _ => {
                let mut all = Vec::new();
                for one in shown {
                    all.push(self.macro_button(one, chip, cx));
                }
                first.children(set).children(all).child(edit)
            }
        })
    }

    pub fn use_macro_set(&mut self, place: usize) {
        if place < self.macros.sets.all.len() && place != self.macros.sets.in_use {
            self.macros.sets.in_use = place;
            self.macros.selected = 0;
            (self.macros.draft, self.macros.gone) = (None, None);
            self.keep_macros();
        }
        let name = self.macros.sets.used().name.clone();
        self.texts.insert(SET_NAME, name);
    }

    /// For the settings.
    pub fn macro_words(&self) -> String {
        let set = self.macros.sets.used();
        format!("{}, {} macros", raw(&set.name), set.macros.len())
    }

    /// The window in which they are changed.
    pub fn open_macros(&mut self) {
        self.dialog = Some(Dialog::Macros);
        let name = self.macros.sets.used().name.clone();
        self.texts.insert(SET_NAME, name);
    }

    // Files

    /// Saves the set in use in a file that others can load.
    pub fn save_macros_to(&self, path: &Path) -> Result<String, String> {
        let sets = Sets {
            all: vec![self.macros.sets.used().clone()],
            in_use: 0,
        };
        perfect_sdr_logbook::write_safely(path, sets.write().as_bytes())
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        Ok(format!("Saved in {}", path.display()))
    }

    /// The name that is offered for this file.
    pub fn macros_file_name(&self) -> String {
        format!("{}.toml", self.macros_stem())
    }

    fn macros_stem(&self) -> String {
        files::clean(&format!("Macros {}", self.macros.sets.used().name))
    }

    /// The same without asking where.
    pub fn save_macros_in_documents(&self) -> Result<String, String> {
        let folder = files::folder(Folder::Documents)?;
        self.save_macros_to(&files::free(&folder, &self.macros_stem(), "toml"))
    }

    /// Adds the sets of a file and uses the first of them.
    pub fn load_macros_from(&mut self, path: &Path) -> Result<String, String> {
        let problem = |e: std::io::Error| format!("Cannot read {}: {e}", path.display());
        let size = std::fs::metadata(path).map_err(problem)?.len();
        if size > import::LARGEST {
            return Err("There are no macros in this file, it is too large".into());
        }
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let sets = import::read(&std::fs::read(path).map_err(problem)?, &name)?;
        let mut first = None;
        let mut count = 0;
        for set in sets {
            if self.macros.sets.is_full() {
                break;
            }
            count += set.macros.len();
            let place = self.macros.sets.add(set);
            first.get_or_insert(place);
        }
        let first = first.ok_or("There is no room for more sets, delete one first")?;
        self.macros.sets.in_use = first;
        self.macros.selected = 0;
        self.keep_macros();
        let name = self.macros.sets.used().name.clone();
        self.texts.insert(SET_NAME, name.clone());
        Ok(format!("{count} macros loaded, in the set {}", raw(name)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_press_the_first_twenty_four() {
        let key = |name: &'static str| key_number(&Keystroke::parse(name).unwrap());
        assert_eq!(key("f1"), Some(0));
        assert_eq!(key("f12"), Some(11));
        assert_eq!(key("shift-f1"), Some(12));
        assert_eq!(key("shift-f12"), Some(23));
        for other in ["f13", "ctrl-f1", "alt-f4", "f", "a"] {
            assert_eq!(key(other), None, "{other}");
        }
        assert_eq!(key_words(11), "F12");
        assert_eq!(key_words(12), "Shift F1");
        assert_eq!(key_words(24), "");
    }

    #[test]
    fn every_mode_has_a_family_to_choose() {
        let all = families();
        assert!(all.contains(&"CW") && all.contains(&"PSK") && all.contains(&"RTTY"));
        assert!(all.iter().all(|f| !f.is_empty()));
    }
}
