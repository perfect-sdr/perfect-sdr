// SPDX-License-Identifier: MPL-2.0

//! The form of a contact with every field that logbooks know, and what every new contact gets by itself.
//!
//! The twelve fields that everybody needs are [`FORM`]. The others stand below them in groups, and each has the name of
//! ADIF as the key of its text, so another part of the app can fill them too, see [`Station::write_field`].

use gpui::{Context, Div, SharedString, Stateful, div, px};
use perfect_sdr_logbook::fields::{self, Field, Kind};
use perfect_sdr_logbook::{Contact as Entry, Online};

use crate::log_table::place_of;
use crate::log_tools::{field_named, set_field};
use crate::station::*;
use crate::theme::*;
use crate::themes::keep;
use crate::words::prelude::*;

/// Fields that every new contact gets, a line for each.
const GIVEN: &str = "Given to new contacts";
pub const GIVEN_FIELD: &str = "Field for new contacts";
pub const GIVEN_VALUE: &str = "Value for new contacts";

pub const MORE_FIELDS: &str = "More fields";
pub const SOLAR: &str = "Write down the solar values";
pub const MINE: &str = "Write down my station";
pub const PLACES: &str = "Write down country and zones";
pub const ENDS: &str = "Write down the end";

pub fn texts() -> impl Iterator<Item = (&'static str, String)> {
    [GIVEN, GIVEN_FIELD, GIVEN_VALUE]
        .map(|n| (n, String::new()))
        .into_iter()
}

/// Fields that the upper part of the form has already.
const ABOVE: [&str; 15] = [
    "CALL",
    "RST_SENT",
    "RST_RCVD",
    "NAME",
    "GRIDSQUARE",
    "SAT_NAME",
    "COMMENT",
    "QSO_DATE",
    "TIME_ON",
    "FREQ",
    "FREQ_RX",
    "BAND",
    "BAND_RX",
    "MODE",
    "SUBMODE",
];

/// The names of groups in the form. The last one has the fields of the person.
pub const OWN_GROUP: &str = "Own fields and those of programs";

/// Whether this text is a field of the form.
pub fn belongs(name: &str) -> bool {
    let is_name = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_';
    FORM.contains(&name)
        || name.len() > 2 && name.contains('_') && name.chars().all(is_name)
        || fields::field(name).is_some()
}

fn in_group(group: &str) -> impl Iterator<Item = &'static Field> {
    let wanted = |f: &&Field| !ABOVE.contains(&f.name) && !f.name.ends_with("_INTL");
    let all = fields::fields().iter().filter(wanted);
    all.filter(move |f| f.group == group)
}

impl Station {
    /// The groups with the number of fields that are filled in.
    pub fn form_groups(&self) -> Vec<(&'static str, usize)> {
        let filled = |name: &&str| !self.text(name).trim().is_empty();
        let known = fields::groups().into_iter().map(|group| {
            let names = in_group(group).map(|f| f.name);
            (group, names.filter(filled).count())
        });
        let own = self.log.own_fields.iter().copied().filter(filled).count();
        known.chain([(OWN_GROUP, own)]).collect()
    }

    /// The fields of the group that is open.
    pub fn group_fields(&self) -> Vec<&'static str> {
        match self.log.group {
            None => Vec::new(),
            Some(OWN_GROUP) => self.log.own_fields.clone(),
            Some(group) => in_group(group).map(|f| f.name).collect(),
        }
    }

    pub fn open_group(&mut self, group: &'static str) {
        self.log.group = (self.log.group != Some(group)).then_some(group);
    }

    /// Puts all fields of a contact into the form.
    pub fn fill_groups(&mut self, entry: &Entry) {
        self.empty_groups();
        for (name, value) in &entry.fields {
            let ours = [perfect_sdr_logbook::LOGBOOK, perfect_sdr_logbook::RECORDING];
            if ABOVE.contains(&name.as_str()) || ours.contains(&name.as_str()) {
                continue;
            }
            let name = match fields::field(name) {
                Some(field) => field.name,
                None => {
                    let name = keep(name);
                    self.log.own_fields.push(name);
                    name
                }
            };
            self.texts.insert(name, fields::meaning(name, value));
        }
    }

    pub fn empty_groups(&mut self) {
        for name in std::mem::take(&mut self.log.own_fields) {
            self.texts.remove(name);
        }
        for field in fields::fields() {
            self.texts.remove(field.name);
        }
    }

    /// Takes over what was typed into the groups.
    pub fn save_groups(&self, entry: &mut Entry) -> Result<(), String> {
        // What the upper part has just changed must not be as before again.
        let before = self.changing.as_ref().and_then(|id| self.entry(id));
        let before = before.unwrap_or_default();
        let known = fields::fields().iter().map(|f| f.name);
        let known = known.filter(|n| !ABOVE.contains(n));
        for name in known.chain(self.log.own_fields.iter().copied()) {
            let Some(typed) = self.texts.get(name) else {
                continue;
            };
            let was = fields::meaning(name, before.get(name));
            if typed.trim() != was.trim() {
                set_field(entry, name, typed)?;
            }
        }
        Ok(())
    }

    /// Fills in a field of the contact that is being written, by its name in ADIF. [`Station::log_contact`] saves it.
    pub fn write_field(&mut self, name: &str, value: &str) -> Result<(), String> {
        let name = field_named(name)?;
        let value = fields::check(&name, value)?;
        let text = match name.as_str() {
            "CALL" => "Call",
            "RST_SENT" => "Sent",
            "RST_RCVD" => "Received",
            "NAME" => "Name",
            "GRIDSQUARE" => "Grid",
            "SAT_NAME" => "Satellite",
            "COMMENT" => "Comment",
            "MODE" | "SUBMODE" => "Mode",
            name if ABOVE.contains(&name) => {
                return Err(format!(
                    "{} comes from the radio and the clock",
                    fields::label(name)
                ));
            }
            name => match fields::field(name) {
                Some(field) => field.name,
                None => {
                    let name = keep(name);
                    if !self.log.own_fields.contains(&name) {
                        self.log.own_fields.push(name);
                    }
                    name
                }
            },
        };
        let shown = fields::meaning(&name, &value);
        self.texts.insert(text, shown);
        Ok(())
    }

    // New contacts

    pub fn given_fields(&self) -> Vec<(String, String)> {
        let lines = self.text(GIVEN).lines();
        let lines = lines.filter_map(|l| l.split_once('\t'));
        lines.map(|(n, v)| (n.into(), v.into())).collect()
    }

    /// Every new contact gets this value. An empty one ends that.
    pub fn give_field(&mut self, name: &str, value: &str) -> Result<String, String> {
        let name = field_named(name)?;
        if ["CALL", "QSO_DATE", "TIME_ON"].contains(&name.as_str()) {
            return Err(format!(
                "{} is different in each contact",
                fields::label(&name)
            ));
        }
        let value = fields::check(&name, value)?.replace(['\t', '\n'], " ");
        let mut all = self.given_fields();
        all.retain(|g| g.0 != name);
        let words = match value.is_empty() {
            true => format!("New contacts get no {} any more", fields::label(&name)),
            false => {
                let words = format!("New contacts get {}: {value}", fields::label(&name));
                all.push((name, value));
                words
            }
        };
        let lines = all.iter().map(|(n, v)| format!("{n}\t{v}"));
        let text = lines.collect::<Vec<_>>().join("\n");
        self.texts.insert(GIVEN, text);
        self.unsaved = true;
        Ok(words)
    }

    pub fn give_typed(&mut self) {
        let (name, value) = (
            self.text(GIVEN_FIELD).to_string(),
            self.text(GIVEN_VALUE).to_string(),
        );
        let result = self.give_field(&name, &value);
        if self.tell(result) {
            self.texts.insert(GIVEN_FIELD, String::new());
            self.texts.insert(GIVEN_VALUE, String::new());
        }
    }

    /// Adds to a new contact what is wanted in each. What is in it already stays.
    pub fn fill_new(&self, entry: &mut Entry) {
        fn add(entry: &mut Entry, name: &str, value: &str) {
            if entry.get(name).is_empty() {
                entry.set(name, value);
            }
        }
        for (name, value) in self.given_fields() {
            add(entry, &name, &value);
        }
        // Somebody may write down old contacts too.
        let fresh = entry
            .began()
            .is_some_and(|b| (now() as i64 - b).abs() < 6 * 3600);
        if self.is_on(MINE) && entry.get("STATION_CALLSIGN") == self.text("Callsign").to_uppercase()
        {
            let power = self.text(crate::cards::OWN[2].0).trim().to_uppercase();
            let watts = power.trim_end_matches('W').trim();
            if watts.parse::<f64>().is_ok_and(|w| w > 0.0) {
                add(entry, "TX_PWR", watts);
            }
            add(entry, "MY_ANTENNA", self.text(crate::cards::OWN[3].0));
            add(entry, "MY_NAME", self.text(crate::cards::OWN[0].0));
        }
        if self.is_on(PLACES) {
            let call = entry.get("CALL").to_string();
            place_of(entry, &self.countries(), &call, false);
        }
        if self.is_on(SOLAR) && fresh && entry.is_shortwave() {
            let time = now();
            if let Some(flux) = self.propagation.sun_now(time).0 {
                add(entry, "SFI", &format!("{flux:.0}"));
            }
            if let Some(kp) = self.propagation.kp_now(time) {
                add(entry, "K_INDEX", &format!("{kp:.0}"));
            }
        }
        if self.is_on(ENDS) && fresh {
            add(entry, "TIME_OFF", &clock().replace(':', ""));
            add(entry, "QSO_DATE_OFF", &date().replace('-', ""));
        }
    }

    // On the screen

    /// What was worked with the callsign that is being typed, and with its country.
    pub fn worked_typed(&self) -> Option<Div> {
        let call = self.text("Call").trim().to_uppercase();
        if call.len() < 3 {
            return None;
        }
        let mut entry = Entry::default();
        entry.set("CALL", &call);
        let kinds = self.worked_kinds(&entry).into_iter().take(2);
        let tables = kinds.map(|(title, kind, key)| self.worked_table(title, kind, &key));
        Some(
            column()
                .flex_none()
                .gap(px(8.0))
                .children(tables.collect::<Vec<_>>()),
        )
    }

    /// The groups as buttons, and the fields of the one that is open. `field` draws one of them.
    pub fn group_parts(
        &self,
        beside: usize,
        field: impl Fn(&Self, &'static str, &'static str, &mut Context<Self>) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let groups = self
            .form_groups()
            .into_iter()
            .filter_map(|(group, filled)| {
                if group == OWN_GROUP && self.log.own_fields.is_empty() {
                    return None;
                }
                let on = self.log.group == Some(group);
                let label = match filled {
                    0 => group.to_string(),
                    n => format!("{} ({n})", crate::words::t(group)),
                };
                let id = SharedString::from(format!("group {group}"));
                Some(button(id, label, on).on_click(Self::act(cx, move |s| s.open_group(group))))
            });
        let groups = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap(px(6.0))
            .children(groups.collect::<Vec<_>>());
        let mut parts = vec![groups];
        let names = self.group_fields();
        for some in names.chunks(beside) {
            let mut line = div().flex().flex_none().gap(px(8.0));
            for name in some {
                let label = keep(&fields::label(name));
                line = line.child(field(self, label, name, cx).flex_1().min_w_0());
            }
            parts.push(line.children((some.len()..beside).map(|_| div().flex_1())));
            // The choices of the field that is being filled in stand right below it.
            let editing = some.iter().find(|n| self.editing == Some(**n));
            let kind = editing.and_then(|n| fields::field(n));
            if let Some((name, values)) = kind.and_then(|f| match f.kind {
                Kind::One(values) => Some((f.name, values)),
                _ => None,
            }) {
                let chosen = self.text(name).to_string();
                let values = values.iter().map(|(value, meaning)| {
                    let id = SharedString::from(format!("choose {value}"));
                    button(id, *meaning, chosen == *meaning).on_click(Self::act(cx, move |s| {
                        s.texts.insert(name, meaning.to_string());
                        s.edit(name);
                    }))
                });
                let values: Vec<_> = values.collect();
                parts.push(
                    div()
                        .flex()
                        .flex_none()
                        .flex_wrap()
                        .gap(px(6.0))
                        .children(values),
                );
            }
        }
        parts
    }

    /// Notes at an online log or for the card that something was sent or received, or that it was not.
    pub fn mark_contacts(
        &mut self,
        ids: &[String],
        place: Option<Online>,
        received: bool,
        on: bool,
    ) -> Result<String, String> {
        let today = crate::records::today();
        let name = place.map_or("Card", Online::label);
        let what = match (received, on) {
            (true, true) => "received",
            (true, false) => "not received",
            (false, true) => "sent",
            (false, false) => "not sent",
        };
        self.fill_many(ids, &format!("{name} {what}"), |_, entry| {
            match (place, received) {
                (None, false) => entry.set_card_sent(on, &today),
                (None, true) => entry.set_card_received(on, &today),
                (Some(place), false) => entry.set_sent_to(place, on, &today),
                (Some(place), true) => entry.set_confirmed_by(place, on, &today),
            }
        })
    }
}

/// The texts of the info buttons.
pub const HELP: &[(&str, &str)] = &[
    (
        MORE_FIELDS,
        "Every field that logbooks know, in groups. A number says how many of a group are filled in.",
    ),
    (
        "New contacts",
        "What each new contact gets by itself, such as your radio or that you want a card. What you type into a contact counts more.",
    ),
    (
        SOLAR,
        "Solar flux and K index of the moment, for contacts on shortwave. They come from the Propagation screen.",
    ),
    (
        MINE,
        "Power, antenna and your name, as they are in Callsign and place.",
    ),
    (
        PLACES,
        "Country, continent, zones and prefix, as they follow from the callsign.",
    ),
    (ENDS, "The moment in which you save the contact is its end."),
    (
        GIVEN_FIELD,
        "Any field of the logbook, such as My radio or Card sent.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_field_is_in_the_form_once() {
        let mut all: Vec<&str> = fields::groups()
            .into_iter()
            .flat_map(in_group)
            .map(|f| f.name)
            .collect();
        all.extend(ABOVE);
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count);
        let there = fields::fields()
            .iter()
            .filter(|f| !f.name.ends_with("_INTL"));
        assert!(there.clone().all(|f| all.contains(&f.name)));
        assert_eq!(there.count(), count);
        for name in ["Call", "QTH", "MY_RIG", "CLUB_NUMBER"] {
            assert!(belongs(name), "{name}");
        }
        for name in ["Callsign", "Search", "CATEGORY-POWER", "Value of the field"] {
            assert!(!belongs(name), "{name}");
        }
    }
}
