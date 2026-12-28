// SPDX-License-Identifier: MPL-2.0

//! Sends macros, and does what stands in them when the text reaches it.
//!
//! In the digital modes the app knows how many letters are still to be sent, so that is when something is done. Morse
//! code is given to the radio as a whole, and there it is done after the transmission.

use std::collections::VecDeque;
use std::path::Path;

use super::fields::{Act, FIRST_NAME, NUMBER};
use super::set::Macro;
use super::{Draft, radio};
use crate::choice::At;
use crate::log_tools::RUNS;
use crate::outgoing::{Keep, TEXT};
use crate::station::*;
use crate::tablet::quick_log;

/// Ticks in a second.
const TICKS: f64 = 40.0;
/// Nobody answers for so many ticks: then the person has most likely left.
const LONGEST: u64 = 60 * 60 * TICKS as u64;

/// What comes before the text of a transmission.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Opening {
    /// The mode is announced with RSID.
    pub rsid: bool,
    /// What is written into the waterfall.
    pub ident: Option<String>,
}

/// A macro that is being sent.
pub struct Run {
    /// What is still to be done: how many letters are behind it, and what.
    acts: VecDeque<(usize, Act)>,
    /// Letters were waiting to be sent, so their number can be trusted.
    began: bool,
    /// Whether the signal goes on after the text.
    stays: bool,
    /// The macro and the seconds after which it comes again.
    again: Option<(Macro, f64)>,
}

/// A macro that waits to be sent once more.
pub struct Again {
    one: Macro,
    at: u64,
    /// When the first one was sent.
    since: u64,
}

impl Station {
    /// Does what the macro with this number does, from 0 in the order of the buttons. The keys F1 to F12 press the first
    /// twelve, with Shift the next.
    pub fn press_macro(&mut self, number: usize) {
        let result = self.send_macro_number(number);
        self.or_say(result);
    }

    pub fn send_macro_number(&mut self, number: usize) -> Result<(), String> {
        let one = self.macro_at(number).cloned();
        let count = self.macros_shown().last().map_or(0, |m| m.0 + 1);
        let one = one.ok_or(match count {
            0 => "There is no macro for this mode".to_string(),
            _ if number >= count => format!("There is no such macro, the last one is {count}"),
            _ => format!("There is no macro {}, the last one is {count}", number + 1),
        })?;
        self.macros.again = None;
        self.send_macro(&one)
    }

    /// Sends a macro as its options say.
    pub fn send_macro(&mut self, one: &Macro) -> Result<(), String> {
        let filled = self.fill_macro(&one.text, self.mode_to_send())?;
        // Nothing is sent if something behind the text cannot be understood.
        for (_, act) in &filled.acts {
            if let Act::Radio(lines) = act {
                for line in lines {
                    radio::read(line)?;
                }
            }
        }
        let (mut text, mut acts) = (filled.text, VecDeque::from(filled.acts));
        let begins = text.len() - text.trim_start().len();
        let is_blank = text.trim().is_empty();
        if one.waits {
            return self.put_macro(one, text, acts);
        }
        let mut again = None;
        let mut stays = one.stays;
        acts.retain(|(_, act)| match act {
            Act::Repeat(seconds) => {
                again = Some((one.clone(), *seconds));
                false
            }
            Act::Rsid => {
                self.macros.opening.rsid = true;
                false
            }
            Act::Ident(text) => {
                self.macros.opening.ident = Some(text.clone());
                false
            }
            _ => true,
        });
        // Behind an end nothing follows.
        let stop = acts
            .iter()
            .position(|(place, act)| *act == Act::Stop && *place > begins);
        if let Some(stop) = stop {
            text.truncate(acts[stop].0);
            acts.truncate(stop);
            stays = false;
        }
        let nothing = is_blank && acts.is_empty();
        // What comes back would never come if the signal does not end.
        stays &= again.is_none();
        let after_text = |a: &(usize, Act)| !is_blank && a.0 > begins;
        while let Some(act) = acts.front().filter(|a| !after_text(a)) {
            let act = act.1.clone();
            acts.pop_front();
            if let Err(e) = self.do_act(act) {
                self.macros.opening = Opening::default();
                return Err(e);
            }
        }
        if nothing && again.is_none() {
            self.macros.opening = Opening::default();
            return Err("There is nothing to send in this macro".into());
        }
        if !is_blank {
            let keep = Keep {
                stays_keyed: stays,
                starts_new_line: one.new_line,
                erases: one.clears,
            };
            if let Err(e) = self.send_macro_text(text.clone(), keep) {
                self.macros.opening = Opening::default();
                return Err(e);
            }
        } else if one.clears {
            self.texts.insert(TEXT, String::new());
        }
        let letters = text.chars().count();
        // What an earlier one still has to do has these letters behind it too.
        let mut all = self
            .macros
            .run
            .take()
            .map_or_else(VecDeque::new, |r| r.acts);
        all.iter_mut().for_each(|a| a.0 += letters);
        let behind = |place: usize| text[place..].trim_end().chars().count();
        all.extend(acts.into_iter().map(|(place, act)| (behind(place), act)));
        self.macros.run = Some(Run {
            acts: all,
            began: false,
            stays,
            again,
        });
        Ok(())
    }

    /// Only into the field, to be changed before it is sent. What the macro does is done at once.
    fn put_macro(
        &mut self,
        one: &Macro,
        text: String,
        acts: VecDeque<(usize, Act)>,
    ) -> Result<(), String> {
        if one.clears {
            self.texts.insert(TEXT, String::new());
        }
        let new_line = one.new_line && !self.text(TEXT).is_empty();
        self.put_into_field(if new_line { format!("\n{text}") } else { text });
        for (_, act) in acts {
            // It would throw away what was just written, and there is nothing to end or to send again.
            if !matches!(act, Act::Erase | Act::Stop | Act::Repeat(_)) {
                self.do_act(act)?;
            }
        }
        if !self.remote {
            self.edit(TEXT);
        }
        Ok(())
    }

    /// What the next transmission begins with, because a macro said so. Taken once.
    pub fn take_opening(&mut self) -> Opening {
        std::mem::take(&mut self.macros.opening)
    }

    /// Ends what a macro still wanted to do, because somebody stopped it or it broke off.
    pub fn halt_macro(&mut self) {
        (self.macros.run, self.macros.again) = (None, None);
        self.macros.opening = Opening::default();
    }

    /// Seconds until a macro is sent again.
    pub fn macro_waits(&self) -> Option<u64> {
        let again = self.macros.again.as_ref()?;
        let left = again.at.saturating_sub(self.ticks) as f64 / TICKS;
        Some(left.ceil() as u64)
    }

    pub(super) fn follow_macro_run(&mut self) {
        if let Some(mut run) = self.macros.run.take() {
            let is_out = self.is_outgoing();
            let left = self.letters_left();
            run.began |= is_out && left > 0;
            let reached = |act: &(usize, Act)| {
                let is_end = matches!(act.1, Act::Picture(_)) && !run.stays;
                !is_out || (run.began && left <= act.0 && !is_end)
            };
            let mut now = Vec::new();
            while let Some(act) = run.acts.front().filter(|a| reached(a)) {
                now.push(act.1.clone());
                run.acts.pop_front();
            }
            match (is_out, run.again.take()) {
                (false, Some((one, seconds))) => {
                    let since = self.macros.again.take().map_or(self.ticks, |a| a.since);
                    self.macros.again = Some(Again {
                        one,
                        at: self.ticks + (seconds * TICKS) as u64,
                        since,
                    });
                }
                (false, None) => self.macros.again = None,
                (true, again) => {
                    run.again = again;
                    self.macros.run = Some(run);
                }
            }
            for act in now {
                let result = self.do_act(act);
                self.or_say(result);
            }
            return;
        }
        let Some(again) = &self.macros.again else {
            return;
        };
        // Somebody writes an answer, so nothing may come between.
        let typed = self
            .editing
            .filter(|f| [TEXT, quick_log::LINE, "Call"].contains(f));
        if typed.is_some_and(|f| !self.text(f).trim().is_empty())
            || self.ticks > again.since + LONGEST
        {
            self.macros.again = None;
            return self.say("The macro is not sent again");
        }
        if self.ticks >= again.at && !self.is_outgoing() {
            let one = again.one.clone();
            if let Err(e) = self.send_macro(&one) {
                self.macros.again = None;
                self.say(e);
            }
        }
    }

    fn do_act(&mut self, act: Act) -> Result<(), String> {
        match act {
            Act::Log => return self.log_from_macro(),
            Act::New => {
                self.quick_clear();
                self.clear_form();
            }
            Act::Next => self.step_number(1),
            Act::Previous => self.step_number(-1),
            Act::Erase => _ = self.texts.insert(TEXT, String::new()),
            Act::EraseReceived => self.at(At::On(self.digital_place()), |s| {
                match s.mode_to_send() == "CW" {
                    true => s.clear_morse(),
                    false => s.clear_digital(),
                }
            }),
            Act::Stop => self.stop_outgoing(),
            Act::Picture(path) => {
                if let Some(path) = path {
                    self.picture_to_send(Path::new(&path))?;
                }
                if self.is_outgoing() {
                    return Err("Something is being sent already".into());
                }
                if self.sends_pictures_between() {
                    return self.send_picture_between();
                }
                self.press_send_picture();
            }
            Act::Radio(lines) => return self.run_radio_lines(&lines),
            // They belong to the transmission as a whole.
            Act::Repeat(_) | Act::Rsid | Act::Ident(_) => {}
        }
        Ok(())
    }

    fn step_number(&mut self, by: i64) {
        // In a contest it goes up with every contact in the logbook.
        if !self.is_on(RUNS) {
            let number = (self.serial_number() + by).max(1);
            self.texts.insert(NUMBER, number.to_string());
            self.unsaved = true;
        }
    }

    /// Saves the contact that is written down, in the line or in the form.
    fn log_from_macro(&mut self) -> Result<(), String> {
        let line = !self.text(quick_log::LINE).trim().is_empty();
        if !line && self.text("Call").trim().is_empty() {
            return Err("There is no callsign to write into the logbook".into());
        }
        match line {
            true => self.quick_add(),
            false => self.log_contact(),
        }
        Ok(())
    }

    /// Whether `{name}` is only the first name.
    pub fn says_first_name(&self) -> bool {
        self.is_on(FIRST_NAME)
    }

    /// The text of the macro that is being changed, as it would be sent.
    pub(super) fn macro_preview(&self) -> Result<String, String> {
        let Some(Draft { .. }) = &self.macros.draft else {
            return Ok(String::new());
        };
        let filled = self.fill_macro(self.text(super::WORDS), self.mode_to_send())?;
        let mut done = String::new();
        let mut from = 0;
        for (place, act) in &filled.acts {
            if let Act::Radio(lines) = act {
                for line in lines {
                    radio::read(line)?;
                }
            }
            done += &filled.text[from..*place];
            done += &format!("[{}]", act.words());
            from = *place;
        }
        done += &filled.text[from..];
        Ok(done)
    }
}
