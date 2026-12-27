// SPDX-License-Identifier: MPL-2.0

//! The first start: an opening picture, and then who the person is, which modules they want and which radio they have.
//!
//! Everything can be skipped, and all of it is in the settings too. It is shown once on a new device and again whenever
//! somebody asks for it. How it looks is in `tablet/welcome.rs`, the waterfall above it in `welcome/fall.rs`.

mod fall;

use gpui::{Context, KeyDownEvent};
use serde_json::{Value, json};

pub use fall::Fall;

use crate::cards::OWN;
use crate::modules::{GROUPS, Group};
use crate::station::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    /// The opening picture.
    Hello,
    You,
    Modules,
    Radio,
}

impl Step {
    pub const ALL: [Step; 4] = [Step::Hello, Step::You, Step::Modules, Step::Radio];

    pub fn name(self) -> &'static str {
        match self {
            Step::Hello => "Welcome",
            Step::You => "Your station",
            Step::Modules => "Modules",
            Step::Radio => "Radio",
        }
    }
}

/// What is typed about the person, in the order of the Tab key.
pub const FIELDS: [&str; 3] = ["Callsign", OWN[0].0, "Grid locator"];

/// The name in the waterfall as long as there is no callsign.
const NAME: &str = "PERFECT SDR";

#[derive(Default)]
pub struct Welcome {
    step: Option<Step>,
    /// The groups that were pressed, by their place in [`GROUPS`]. A module that was switched alone does not change them.
    picked: Vec<usize>,
    pub fall: Fall,
}

impl Welcome {
    pub fn step(&self) -> Option<Step> {
        self.step
    }

    pub fn is_open(&self) -> bool {
        self.step.is_some()
    }

    pub fn has_picked(&self, group: usize) -> bool {
        self.picked.contains(&group)
    }

    /// Whether sticks that are plugged in now have to appear.
    pub fn wants_radios(&self) -> bool {
        self.step == Some(Step::Radio)
    }

    /// Whether the map that finds the grid locator is shown.
    pub fn asks_place(&self) -> bool {
        self.step == Some(Step::You)
    }
}

impl Station {
    /// Begins with the opening picture. What is set already stays.
    pub fn open_welcome(&mut self) {
        self.show(Screen::Receive);
        self.dialog = None;
        self.welcome.picked = match self.modules_left_out() {
            0 => vec![0],
            _ => Vec::new(),
        };
        self.go_to_step(Step::Hello);
    }

    fn go_to_step(&mut self, step: Step) {
        (self.editing, self.popup, self.hint) = (None, None, None);
        self.welcome.step = Some(step);
        self.scroll_up("welcome");
        match step {
            // On a phone the keyboard would cover what the page is about.
            Step::You if !crate::MOBILE && self.text(FIELDS[0]).is_empty() => {
                self.editing = Some(FIELDS[0]);
            }
            Step::Radio => self.look_for_sticks(),
            _ => {}
        }
    }

    fn move_step(&mut self, by: isize) {
        let Some(step) = self.welcome.step else {
            return;
        };
        let place = Step::ALL.iter().position(|s| *s == step).unwrap_or(0);
        match place.checked_add_signed(by).and_then(|p| Step::ALL.get(p)) {
            Some(step) => self.go_to_step(*step),
            None if by > 0 => self.end_welcome(),
            None => {}
        }
    }

    pub fn next_step(&mut self) {
        self.move_step(1);
    }

    pub fn previous_step(&mut self) {
        self.move_step(-1);
    }

    /// Closes it, at the end or before. It does not come back by itself.
    pub fn end_welcome(&mut self) {
        let Some(step) = self.welcome.step.take() else {
            return;
        };
        self.welcome.fall = Fall::default();
        self.editing = None;
        self.config.welcomed = true;
        if step == Step::Radio && crate::report::built_in().is_some() {
            // That page says it.
            self.config.told_reports = true;
        }
        self.save();
        self.tell_about_reports();
    }

    /// Chooses a group or takes it back. Everything and single groups exclude each other.
    pub fn pick_group(&mut self, group: usize) {
        let picked = &mut self.welcome.picked;
        if let Some(place) = picked.iter().position(|p| *p == group) {
            picked.remove(place);
        } else if group == 0 {
            *picked = vec![0];
        } else {
            picked.retain(|p| *p != 0);
            picked.push(group);
        }
        let groups: Vec<&Group> = picked.iter().map(|p| &GROUPS[*p]).collect();
        self.use_groups(&groups);
    }

    /// Country and zones, as far as the letters of the callsign tell them.
    pub fn callsign_words(&self) -> Option<String> {
        let call = self.text(FIELDS[0]).trim().to_string();
        if call.chars().count() < 3 {
            return None;
        }
        let countries = self.countries();
        let place = countries.find(&call)?;
        let name = &place.part.unwrap_or(place.entity).name;
        Some(format!(
            "{name}, CQ zone {}, ITU zone {}",
            place.cq, place.itu
        ))
    }

    /// Where the map begins while there is no grid locator.
    pub fn callsign_place(&self) -> Option<(f64, f64)> {
        self.callsign_words()?;
        let countries = self.countries();
        let place = countries.find(self.text(FIELDS[0]))?;
        Some((place.latitude, place.longitude))
    }

    /// What the waterfall of the open page shows.
    fn sent_text(&self) -> String {
        let call = self.text(FIELDS[0]).trim().to_uppercase();
        match self.welcome.step {
            Some(Step::Hello) | None => NAME.into(),
            _ if call.is_empty() => NAME.into(),
            Some(Step::Radio) => format!("CQ DE {call}"),
            _ => call,
        }
    }

    /// Receives the next line of the waterfall.
    pub fn follow_welcome(&mut self, cx: &mut Context<Self>) {
        if self.welcome.is_open() && self.ticks.is_multiple_of(2) {
            let text = self.sent_text();
            let palette = self.config.palette;
            // Above a page it is read, and must not distract.
            let stays = self.welcome.step != Some(Step::Hello);
            self.welcome.fall.receive(&text, stays, palette, cx);
        }
    }

    /// Everything that is typed while it is open.
    pub fn welcome_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let pressed = key.key.as_str();
        if let Some(field) = self.editing {
            let place = FIELDS.iter().position(|f| *f == field);
            match (pressed, place) {
                ("tab", Some(place)) => {
                    let step = if key.modifiers.shift { 2 } else { 1 };
                    self.editing = Some(FIELDS[(place + step) % FIELDS.len()]);
                }
                ("enter", Some(place)) => match FIELDS.get(place + 1) {
                    Some(next) => self.editing = Some(next),
                    None => self.next_step(),
                },
                _ => self.edit_key(field, event, cx),
            }
            return;
        }
        match pressed {
            "enter" => self.next_step(),
            "escape" => self.previous_step(),
            _ => {}
        }
    }

    /// The same for other programs.
    pub fn setup_command(
        &mut self,
        action: Option<&str>,
        groups: Option<&str>,
    ) -> Result<Value, String> {
        if let Some(names) = groups {
            let names = names.split(',').map(str::trim).filter(|n| !n.is_empty());
            let find = |name: &str| {
                let mut all = GROUPS.iter();
                let found = all.position(|g| g.name.eq_ignore_ascii_case(name));
                found.ok_or_else(|| {
                    let all: Vec<_> = GROUPS.iter().map(|g| g.name).collect();
                    format!("There is no group \"{name}\". Possible: {}", all.join(", "))
                })
            };
            let picked = names.map(find).collect::<Result<Vec<_>, _>>()?;
            let groups: Vec<&Group> = picked.iter().map(|p| &GROUPS[*p]).collect();
            self.use_groups(&groups);
            self.welcome.picked = picked;
        }
        match action {
            None | Some("state") => {}
            Some("open") => self.open_welcome(),
            Some("next") => self.next_step(),
            Some("back") => self.previous_step(),
            Some("close") => self.end_welcome(),
            Some(_) => return Err("action must be state, open, next, back or close".into()),
        }
        let mut state = self.modules_state();
        state["page"] = json!(self.welcome.step.map(Step::name));
        Ok(state)
    }
}
