// SPDX-License-Identifier: MPL-2.0

//! Writing what the callbooks know into contacts: a new one, chosen ones, or all.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use perfect_sdr_entity::{How, Person, write_way};
use perfect_sdr_logbook::Contact as Entry;

use super::ask::{Access, Source};
use super::is_call;
use crate::station::Station;

/// What completing many contacts may change.
pub const HOW: &str = "Fields to fill in";
pub const EMPTY: &str = "Only empty fields";
pub const ALL: &str = "All fields";

/// Between two callsigns when many contacts are completed. These servers are run by few people.
const GENTLE: Duration = Duration::from_millis(1500);

/// Completing contacts that are in the logbook already.
pub struct Round {
    /// Callsigns with the ids of their contacts.
    left: VecDeque<(String, Vec<String>)>,
    how: How,
    all: usize,
    found: usize,
    changed: usize,
    last: Option<Instant>,
}

impl Station {
    /// Adds what is known to a contact: from the person, and the way there.
    fn complete_from(&self, person: &Person, entry: &mut Entry, how: How) {
        person.write(entry, how);
        let home = self.sky.home().map(|h| (h.latitude, h.longitude));
        write_way(entry, home, how);
    }

    /// Adds what the callbooks and earlier contacts know to a new contact, now or once the answers are there.
    pub fn complete_entry(&mut self, id: &str, entry: &mut Entry) {
        let call = entry.get("CALL").trim().to_uppercase();
        if !self.may_complete(&call) || !is_call(&call) || self.entry(id).is_some() {
            return;
        }
        if let Some(found) = self.found_person(&call) {
            self.complete_from(&found.person, entry, How::Empty);
        }
        if !self.missing(&call).is_empty() {
            self.lookup.waiting.push((call, id.into()));
        }
    }

    /// Completes the contacts with this callsign for which somebody waits.
    pub(super) fn complete_waiting(&mut self, call: &str) {
        let waiting = std::mem::take(&mut self.lookup.waiting);
        let (now, later): (Vec<_>, Vec<_>) = waiting.into_iter().partition(|w| w.0 == call);
        self.lookup.waiting = later;
        let ids: Vec<String> = now.into_iter().map(|w| w.1).collect();
        if let Some(found) = self.found_person(call) {
            self.write_into(&ids, &found.person, How::Empty);
        }
    }

    /// Returns how many of the contacts have changed.
    fn write_into(&mut self, ids: &[String], person: &Person, how: How) -> usize {
        let mut done = Vec::new();
        for id in ids {
            // Somebody is correcting it right now.
            if self.changing.as_ref() == Some(id) {
                continue;
            }
            if let Some(before) = self.entry(id) {
                let mut entry = before.clone();
                self.complete_from(person, &mut entry, how);
                if entry != before {
                    done.push((id.clone(), entry));
                }
            }
        }
        let count = done.len();
        if count > 0
            && let Err(e) = self.save_entries(done)
        {
            self.complain("callbook", e);
            return 0;
        }
        count
    }

    /// Whether many contacts are being completed.
    pub fn is_completing(&self) -> bool {
        self.lookup.round.is_some()
    }

    /// Begins to complete all contacts without name or grid, or stops it.
    pub fn complete_logbook(&mut self) {
        let how = match self.option(HOW) {
            ALL => How::All,
            _ => How::Empty,
        };
        self.complete_logbook_with(how);
    }

    pub fn complete_logbook_with(&mut self, how: How) {
        if self.stop_completing() {
            return;
        }
        // With all fields also those that have a name can get a new address.
        let lacks = |c: &&crate::records::Contact| {
            how == How::All || c.name.is_empty() || c.grid.is_empty()
        };
        let ids: Vec<String> = self
            .contacts
            .iter()
            .filter(lacks)
            .map(|c| c.id.clone())
            .collect();
        if ids.is_empty() {
            return self.say("Every contact has a name and a grid already");
        }
        if let Err(e) = self.complete_with(&ids, how) {
            self.say(e);
        }
    }

    /// Returns whether there was something to stop.
    pub fn stop_completing(&mut self) -> bool {
        let was = self.lookup.round.take().is_some();
        if was {
            self.say("Stopped");
        }
        was
    }

    /// Asks about these contacts, for what is empty in them.
    pub fn complete_these(&mut self, ids: &[String]) {
        if let Err(e) = self.complete_with(ids, How::Empty) {
            self.say(e);
        }
    }

    /// Looks up the callsigns of these contacts one after the other and writes what is found into them. Everything is
    /// saved in a file before.
    pub fn complete_with(&mut self, ids: &[String], how: How) -> Result<(), String> {
        if self.lookup.round.is_some() {
            return Err("Other contacts are being completed".into());
        }
        if let Err(e) = self.callbook_ready() {
            return Err(match e {
                "" => "Choose a callbook first",
                e => e,
            }
            .into());
        }
        let mut left: VecDeque<(String, Vec<String>)> = VecDeque::new();
        let mut places = std::collections::HashMap::new();
        for id in ids {
            let contact = self.contact_by_id(id);
            let call = contact
                .ok_or(format!("There is no contact {id}"))?
                .call
                .clone();
            if !is_call(&call) {
                continue;
            }
            let at = *places.entry(call.clone()).or_insert_with(|| {
                left.push_back((call, Vec::new()));
                left.len() - 1
            });
            left[at].1.push(id.clone());
        }
        if left.is_empty() {
            return Err("None of these contacts has a callsign that can be looked up".into());
        }
        let saved = self.whole_backup("Before the callbook")?;
        for state in self.lookup.states.values_mut() {
            (state.failed, state.refused) = (0, None);
        }
        self.lookup.round = Some(Round {
            all: left.len(),
            left,
            how,
            found: 0,
            changed: 0,
            last: None,
        });
        self.say(saved.0);
        Ok(())
    }

    /// The person that is written in a round. With all fields it is what the callbooks say, not the logbook itself.
    fn found_for_round(&self, call: &str, how: How) -> Option<std::rc::Rc<Person>> {
        match how {
            How::Empty => self.found_person(call).map(|f| f.person.clone()),
            How::All => {
                let mut order = self.sources();
                order.retain(|s| *s != Source::Logbook);
                self.put_together(call, &order).map(|f| f.person)
            }
        }
    }

    /// Whom to ask next. One callbook after the other, and only as long as something is missing.
    pub(super) fn next_of_round(&mut self) -> Option<(String, Vec<Access>)> {
        loop {
            let round = self.lookup.round.as_ref()?;
            let how = round.how;
            let Some((call, ids)) = round.left.front().cloned() else {
                let (all, found, changed) = (round.all, round.found, round.changed);
                self.lookup.round = None;
                self.say(format!(
                    "{found} of {all} callsigns are in the callbook, {changed} contacts completed"
                ));
                return None;
            };
            // Nobody is left who could answer.
            let accesses = self.accesses();
            let states = &self.lookup.states;
            let lost = |a: &Access| {
                let state = states.get(&a.source);
                state.is_some_and(|s| s.failed >= super::PATIENCE || s.refused.as_ref() == Some(a))
            };
            if accesses.iter().all(lost) {
                let why = accesses
                    .iter()
                    .find_map(|a| states.get(&a.source)?.trouble.clone());
                self.lookup.round = None;
                self.say(why.unwrap_or("Stopped".into()));
                return None;
            }
            let person = self.found_for_round(&call, how);
            let mut missing = self.missing(&call);
            if person.as_ref().is_some_and(|p| p.is_complete()) {
                missing.clear();
            }
            if !missing.is_empty() {
                let round = self.lookup.round.as_mut()?;
                let online = missing[0].source.is_online();
                if online && round.last.is_some_and(|t| t.elapsed() < GENTLE) {
                    return None;
                }
                if online {
                    round.last = Some(Instant::now());
                }
                missing.truncate(1);
                return Some((call, missing));
            }
            let answers = self.lookup.kept.get(&call);
            let known = answers.is_some_and(|a| a.values().any(Option::is_some));
            let changed = person.map_or(0, |p| self.write_into(&ids, &p, how));
            let round = self.lookup.round.as_mut()?;
            round.left.pop_front();
            round.found += usize::from(known);
            round.changed += changed;
            // The window is drawn between two of them, because each can save.
            if changed > 0 {
                return None;
            }
        }
    }

    /// A callbook that had an error is not asked again about the same callsign.
    pub(super) fn end_of_round_call(&mut self, call: &str) {
        let answered = self.lookup.kept.contains_key(call);
        if let Some(round) = &mut self.lookup.round
            && !answered
            && round.left.front().is_some_and(|f| f.0 == call)
        {
            round.left.pop_front();
        }
    }

    pub fn completing_words(&self) -> String {
        match &self.lookup.round {
            Some(r) => format!("{} of {} callsigns", r.all - r.left.len(), r.all),
            None => String::new(),
        }
    }
}
