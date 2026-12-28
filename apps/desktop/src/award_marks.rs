// SPDX-License-Identifier: MPL-2.0

//! Which credits of awards were asked for and given. Every contact has both lists in the fields `CREDIT_SUBMITTED` and
//! `CREDIT_GRANTED` of ADIF, such as `DXCC:card&lotw,WAS_BAND:lotw`, so other programs know them too.

use perfect_sdr_entity::{Award, Filter};
use perfect_sdr_logbook::Contact as Entry;

use crate::records::plural;
use crate::station::*;

const SUBMITTED: &str = "CREDIT_SUBMITTED";
const GRANTED: &str = "CREDIT_GRANTED";

/// What is looked for among the credits of a contact.
pub const FIND: &str = "Find a credit";

/// More callsigns than fit into the search of the logbook.
const MOST_CALLS: usize = 40;

/// The credits that ADIF knows, and what they are for. From the Credit enumeration of ADIF 3.1.8
/// (<https://adif.org/adif>).
pub const CREDITS: &[(&str, &str)] = &[
    ("CQDX", "CQ DX"),
    ("CQDX_BAND", "CQ DX, band"),
    ("CQDX_MODE", "CQ DX, mode"),
    ("CQDX_MOBILE", "CQ DX, mobile"),
    ("CQDX_QRP", "CQ DX, QRP"),
    ("CQDX_SATELLITE", "CQ DX, satellite"),
    ("CQDXFIELD", "CQ DX Field"),
    ("CQDXFIELD_BAND", "CQ DX Field, band"),
    ("CQDXFIELD_MODE", "CQ DX Field, mode"),
    ("CQDXFIELD_MOBILE", "CQ DX Field, mobile"),
    ("CQDXFIELD_QRP", "CQ DX Field, QRP"),
    ("CQDXFIELD_SATELLITE", "CQ DX Field, satellite"),
    ("CQWAZ_MIXED", "CQ WAZ"),
    ("CQWAZ_BAND", "CQ WAZ, band"),
    ("CQWAZ_MODE", "CQ WAZ, mode"),
    ("CQWAZ_SATELLITE", "CQ WAZ, satellite"),
    ("CQWAZ_EME", "CQ WAZ, moon"),
    ("CQWAZ_MOBILE", "CQ WAZ, mobile"),
    ("CQWAZ_QRP", "CQ WAZ, QRP"),
    ("CQWPX", "CQ WPX"),
    ("CQWPX_BAND", "CQ WPX, band"),
    ("CQWPX_MODE", "CQ WPX, mode"),
    ("DXCC", "DXCC"),
    ("DXCC_BAND", "DXCC, band"),
    ("DXCC_MODE", "DXCC, mode"),
    ("DXCC_SATELLITE", "DXCC, satellite"),
    ("EAUSTRALIA", "eAustralia"),
    ("ECANADA", "eCanada"),
    ("ECOUNTY_STATE", "eCounty, state"),
    ("EDX", "eDX"),
    ("EDX100", "eDX100"),
    ("EDX100_BAND", "eDX100, band"),
    ("EDX100_MODE", "eDX100, mode"),
    ("EECHOLINK50", "eEcholink50"),
    ("EGRID_BAND", "eGrid, band"),
    ("EGRID_SATELLITE", "eGrid, satellite"),
    ("EPFX300", "ePFX300"),
    ("EPFX300_MODE", "ePFX300, mode"),
    ("EWAS", "eWAS"),
    ("EWAS_BAND", "eWAS, band"),
    ("EWAS_MODE", "eWAS, mode"),
    ("EWAS_SATELLITE", "eWAS, satellite"),
    ("EZ40", "eZ40"),
    ("EZ40_MODE", "eZ40, mode"),
    ("FFMA", "FFMA"),
    ("IOTA", "IOTA"),
    ("IOTA_BASIC", "IOTA 100 islands"),
    ("IOTA_CONT", "IOTA, continent"),
    ("IOTA_GROUP", "IOTA, group"),
    ("RDA", "RDA"),
    ("USACA", "USA-CA"),
    ("VUCC_BAND", "VUCC, band"),
    ("VUCC_SATELLITE", "VUCC, satellite"),
    ("WAB", "WAB"),
    ("WAC", "WAC"),
    ("WAC_BAND", "WAC, band"),
    ("WAE", "WAE"),
    ("WAE_BAND", "WAE, band"),
    ("WAE_MODE", "WAE, mode"),
    ("WAIP", "WAIP"),
    ("WAIP_BAND", "WAIP, band"),
    ("WAIP_MODE", "WAIP, mode"),
    ("WAS", "WAS"),
    ("WAS_BAND", "WAS, band"),
    ("WAS_EME", "WAS, moon"),
    ("WAS_MODE", "WAS, mode"),
    ("WAS_NOVICE", "WAS, novice"),
    ("WAS_QRP", "WAS, QRP"),
    ("WAS_SATELLITE", "WAS, satellite"),
    ("WITUZ", "WITUZ"),
    ("WITUZ_BAND", "WITUZ, band"),
];

/// Whether the award, or one of its lines, has a name for its credit.
pub fn has_credits(award: &Award) -> bool {
    !award.credit.is_empty() || award.parts.iter().any(|p| !p.credit.is_empty())
}

/// What can be noted for a credit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    Submitted,
    Granted,
    /// Neither of them.
    Nothing,
}

impl Mark {
    pub const ALL: [Mark; 3] = [Mark::Submitted, Mark::Granted, Mark::Nothing];

    pub fn label(self) -> &'static str {
        match self {
            Mark::Submitted => "Submitted",
            Mark::Granted => "Granted",
            Mark::Nothing => "None",
        }
    }
}

/// A credit of one contact, as the list to tick shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Credit {
    pub name: String,
    pub label: String,
    pub mark: Mark,
}

/// The names in such a field, without how each was confirmed.
pub fn credit_names(field: &str) -> Vec<&str> {
    let name = |c: &str| c.split(':').next().map(str::len);
    let all = field.split(',').map(str::trim);
    all.filter(|c| !c.is_empty())
        .map(|c| c[..name(c).unwrap_or(c.len())].trim())
        .collect()
}

/// The field with this credit in it, or without it. `how` is with what it was confirmed, such as `card&lotw`.
fn with(field: &str, credit: &str, how: Option<&str>) -> String {
    let is = |c: &&str| {
        let name = c.split(':').next().unwrap_or_default().trim();
        name.eq_ignore_ascii_case(credit)
    };
    let all = field.split(',').map(str::trim).filter(|c| !c.is_empty());
    let mut all: Vec<String> = all.filter(|c| !is(c)).map(String::from).collect();
    match how {
        Some("") => all.push(credit.into()),
        Some(how) => all.push(format!("{credit}:{how}")),
        None => {}
    }
    all.join(",")
}

/// Behind the colon of this credit.
fn how_of(field: &str, credit: &str) -> Option<String> {
    field.split(',').find_map(|c| {
        let (name, how) = c.split_once(':').unwrap_or((c, ""));
        let same = name.trim().eq_ignore_ascii_case(credit);
        same.then(|| how.trim().to_string())
    })
}

/// How a contact was confirmed, in the words of ADIF.
fn proofs_of(entry: &Entry) -> String {
    let all = [
        ("QSL_RCVD", "card"),
        ("LOTW_QSL_RCVD", "lotw"),
        ("EQSL_QSL_RCVD", "eqsl"),
    ];
    let yes = |name: &str| matches!(entry.get(name).trim(), "Y" | "V" | "y" | "v");
    let all = all.into_iter().filter(|p| yes(p.0)).map(|p| p.1);
    all.collect::<Vec<_>>().join("&")
}

/// Notes a credit in a contact. Returns whether that changes something.
pub fn set_mark(entry: &mut Entry, credit: &str, mark: Mark) -> bool {
    let before = [SUBMITTED, GRANTED].map(|f| entry.get(f).to_string());
    let there = how_of(&before[0], credit).or_else(|| how_of(&before[1], credit));
    let how = there
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| proofs_of(entry));
    let how = Some(how.as_str());
    let after = match mark {
        Mark::Submitted => [
            with(&before[0], credit, how),
            with(&before[1], credit, None),
        ],
        Mark::Granted => [
            with(&before[0], credit, None),
            with(&before[1], credit, how),
        ],
        Mark::Nothing => [
            with(&before[0], credit, None),
            with(&before[1], credit, None),
        ],
    };
    entry.set(SUBMITTED, &after[0]);
    entry.set(GRANTED, &after[1]);
    let order = |f: &str| {
        let mut all: Vec<String> = f.split(',').map(|c| c.trim().to_uppercase()).collect();
        all.sort();
        all
    };
    order(&before[0]) != order(&after[0]) || order(&before[1]) != order(&after[1])
}

/// How a mark stands in a contact.
fn mark_in(entry: &Entry, credit: &str) -> Mark {
    let has = |field| {
        let names = credit_names(entry.get(field));
        names.iter().any(|n| n.eq_ignore_ascii_case(credit))
    };
    match (has(GRANTED), has(SUBMITTED)) {
        (true, _) => Mark::Granted,
        (_, true) => Mark::Submitted,
        _ => Mark::Nothing,
    }
}

/// The last marks, to take them back.
pub struct Before {
    what: String,
    /// The contact, and both fields as they were.
    contacts: Vec<(String, [String; 2])>,
}

impl Station {
    /// Notes for contacts that their credit for this part of an award was asked for or given.
    pub fn mark_award(
        &mut self,
        award: &Award,
        filter: &Filter,
        ids: &[String],
        mark: Mark,
    ) -> Result<String, String> {
        if !has_credits(award) {
            return Err(format!(
                "{} has no credits that could be asked for",
                award.short
            ));
        }
        let log = self.award_log();
        let mut wanted = Vec::new();
        // Whoever asks for something does not want to lose what was given already.
        let mut given = 0;
        for id in ids {
            let (Some(q), Some(entry)) = (log.contact(id), self.entry(id)) else {
                continue;
            };
            let credits = award.credits(q, filter);
            let is_given = |c: &String| mark_in(&entry, c) == Mark::Granted;
            if mark == Mark::Submitted && !credits.is_empty() && credits.iter().all(is_given) {
                given += 1;
                continue;
            }
            wanted.push((id.clone(), credits));
        }
        if !wanted.is_empty() && wanted.iter().all(|w| w.1.is_empty()) {
            return Err(
                "This line has no credit of its own. Choose another line of the totals".into(),
            );
        }
        let count = self.write_marks(&award.short, wanted, mark)?;
        let count = plural(count, "contact");
        let words = match mark {
            Mark::Submitted => format!("{count} marked as submitted for {}", award.short),
            Mark::Granted => format!("{count} marked as granted for {}", award.short),
            Mark::Nothing => format!("The mark for {} is gone in {count}", award.short),
        };
        Ok(match given {
            0 => words,
            n => format!("{words}. {n} were granted already"),
        })
    }

    fn write_marks(
        &mut self,
        what: &str,
        wanted: Vec<(String, Vec<String>)>,
        mark: Mark,
    ) -> Result<usize, String> {
        let (mut before, mut after) = (Vec::new(), Vec::new());
        for (id, credits) in wanted {
            let Some(mut entry) = self.entry(&id) else {
                continue;
            };
            let old = [SUBMITTED, GRANTED].map(|f| entry.get(f).to_string());
            let mut changed = false;
            for credit in &credits {
                changed |= set_mark(&mut entry, credit, mark);
            }
            if changed {
                before.push((id.clone(), old));
                after.push((id, entry));
            }
        }
        let count = after.len();
        if count > 0 {
            self.save_entries(after)?;
            self.awards.before = Some(Before {
                what: format!("{what}, {}", plural(count, "contact")),
                contacts: before,
            });
        }
        Ok(count)
    }

    /// What can be undone, in words.
    pub fn award_undo(&self) -> Option<&str> {
        self.awards.before.as_ref().map(|b| b.what.as_str())
    }

    /// Puts the credits back to how they were. Whatever else was changed since then stays.
    pub fn undo_award_marks(&mut self) -> Result<String, String> {
        let before = self.awards.before.take();
        let before = before.ok_or("There is nothing to undo")?;
        let mut after = Vec::new();
        for (id, [submitted, granted]) in before.contacts {
            if let Some(mut entry) = self.entry(&id) {
                entry.set(SUBMITTED, &submitted);
                entry.set(GRANTED, &granted);
                after.push((id, entry));
            }
        }
        self.save_entries(after)?;
        Ok(format!("Undone: {}", before.what))
    }

    // One contact

    /// All credits there are, with those of own awards, and how they stand in a contact.
    pub fn credits_of(&self, id: &str) -> Vec<Credit> {
        let Some(entry) = self.entry(id) else {
            return Vec::new();
        };
        let mut all: Vec<(String, String)> = CREDITS
            .iter()
            .map(|c| (c.0.to_string(), c.1.to_string()))
            .collect();
        let mut add = |name: &str, label: String| {
            if !all.iter().any(|c| c.0.eq_ignore_ascii_case(name)) {
                all.push((name.to_string(), label));
            }
        };
        for award in &self.awards().0 {
            let known = CREDITS.iter().any(|c| c.0.starts_with(&award.credit));
            if !award.credit.is_empty() && !known {
                add(&award.credit, award.short.clone());
                add(
                    &format!("{}_BAND", award.credit),
                    format!("{}, band", award.short),
                );
                add(
                    &format!("{}_MODE", award.credit),
                    format!("{}, mode", award.short),
                );
            }
        }
        for award in &self.awards().0 {
            for part in award.parts.iter().filter(|p| !p.credit.is_empty()) {
                add(&part.credit, format!("{}, {}", award.short, part.label));
            }
        }
        // What another program wrote is shown too.
        for field in [SUBMITTED, GRANTED] {
            for name in credit_names(entry.get(field)) {
                add(&name.to_uppercase(), name.to_string());
            }
        }
        all.sort_by_cached_key(|c| c.1.to_lowercase());
        let credit = |(name, label): (String, String)| Credit {
            mark: mark_in(&entry, &name),
            name,
            label,
        };
        all.into_iter().map(credit).collect()
    }

    pub fn set_credit(&mut self, id: &str, name: &str, mark: Mark) -> Result<String, String> {
        let call = self
            .contact_by_id(id)
            .map(|c| c.call.clone())
            .ok_or(format!("There is no contact with the id \"{id}\""))?;
        let wanted = vec![(id.to_string(), vec![name.to_uppercase()])];
        self.write_marks(name, wanted, mark)?;
        Ok(format!("{name} with {call}: {}", mark.label()))
    }

    /// What is noted in a contact, and everything else that could be, as far as it fits what is looked for.
    pub fn credits_found(&self, id: &str) -> (Vec<Credit>, Vec<Credit>) {
        let find = self.text(FIND).trim().to_lowercase();
        let mut all = self.credits_of(id);
        all.retain(|c| {
            c.mark != Mark::Nothing
                || c.label.to_lowercase().contains(&find)
                || c.name.to_lowercase().contains(&find)
        });
        all.into_iter().partition(|c| c.mark != Mark::Nothing)
    }

    /// A touch on a credit: nothing, submitted, granted, and nothing again.
    pub fn next_mark(&mut self, id: &str, name: &str) {
        let all = self.credits_of(id);
        let now = all.iter().find(|c| c.name == name);
        let next = match now.map(|c| c.mark) {
            Some(Mark::Submitted) => Mark::Granted,
            Some(Mark::Granted) => Mark::Nothing,
            _ => Mark::Submitted,
        };
        let result = self.set_credit(id, name, next);
        self.tell(result);
    }

    // Contacts that were chosen in the list of an award

    /// Those that are ticked and still in the list.
    pub fn chosen_award_contacts(&self) -> Vec<String> {
        let Some(award) = self.open_award() else {
            return Vec::new();
        };
        let chosen = &self.awards.look.chosen;
        if chosen.is_empty() {
            return Vec::new();
        }
        let mut ids: Vec<String> = Vec::new();
        for made in self.award_contacts(&award, &self.award_view()).iter() {
            if chosen.contains(&made.id) && !ids.contains(&made.id) {
                ids.push(made.id.clone());
            }
        }
        ids
    }

    pub fn choose_award_contact(&mut self, id: &str) {
        let chosen = &mut self.awards.look.chosen;
        if !chosen.remove(id) {
            chosen.insert(id.into());
        }
    }

    /// All contacts of the list, or none if all are chosen already.
    pub fn choose_all_award_contacts(&mut self) {
        let Some(award) = self.open_award() else {
            return;
        };
        let list = self.award_contacts(&award, &self.award_view());
        let all = list.iter().all(|m| self.awards.look.chosen.contains(&m.id));
        self.awards.look.chosen = match all {
            true => Default::default(),
            false => list.iter().map(|m| m.id.clone()).collect(),
        };
    }

    /// Marks what is chosen on the screen.
    pub fn mark_chosen(&mut self, mark: Mark) {
        let (ids, award) = (self.chosen_award_contacts(), self.open_award());
        let (Some(award), false) = (award, ids.is_empty()) else {
            return self.say("Choose contacts first");
        };
        let view = self.award_view();
        let row = self.row_named(&award, view.base, &view.row);
        let result = self.mark_award(&award, &row.filter, &ids, mark);
        self.tell(result);
    }

    pub fn undo_marks(&mut self) {
        let result = self.undo_award_marks();
        self.tell(result);
    }

    /// Chooses these contacts in the logbook, whatever was filtered there, and opens what is done with their cards.
    pub fn cards_for(&mut self, ids: &[String]) -> Result<String, String> {
        if ids.is_empty() {
            return Err("Choose contacts first".into());
        }
        for text in ["Search", "Call", crate::log_table::VIEW] {
            self.texts.insert(text, String::new());
        }
        for filter in ["Band", "Contact mode", "Card state", crate::own::LOGGED_AS] {
            self.set_option(filter, "All");
        }
        self.show(Screen::Logbook);
        self.log.chosen = ids.iter().cloned().collect();
        self.open_log_tab("Cards and labels");
        Ok(format!("{} chosen", plural(ids.len(), "contact")))
    }

    pub fn cards_of_chosen(&mut self) {
        let ids = self.chosen_award_contacts();
        let result = self.cards_for(&ids);
        self.tell(result);
    }

    /// Prints address labels for the cards of these contacts.
    pub fn labels_for(
        &mut self,
        ids: &[String],
        cx: &mut gpui::Context<Self>,
    ) -> Result<String, String> {
        self.cards_for(ids)?;
        self.print_labels(cx)
    }

    /// Shows the contacts in the logbook: one is chosen there, several are searched for by their callsigns.
    pub fn show_in_logbook(&mut self, ids: &[String]) -> Result<String, String> {
        let first = ids.first().ok_or("Choose contacts first")?.clone();
        let mut calls: Vec<String> = Vec::new();
        for id in ids {
            let call = self.contact_by_id(id).map(|c| c.call.to_uppercase());
            if let Some(call) = call.filter(|c| !calls.contains(c)) {
                calls.push(call);
            }
        }
        if calls.len() > MOST_CALLS {
            return Err(format!(
                "Choose contacts with at most {MOST_CALLS} callsigns to see them in the logbook"
            ));
        }
        let search = match ids.len() {
            1 => String::new(),
            _ => format!("call:{}", calls.join(",")),
        };
        for filter in ["Band", "Contact mode", "Card state"] {
            self.set_option(filter, "All");
        }
        self.show_award_contact(&first);
        self.texts.insert("Search", search);
        Ok(match ids.len() {
            1 => format!("The contact with {} is in the logbook", calls.join("")),
            _ => format!("The logbook shows all contacts with {}", calls.join(", ")),
        })
    }

    pub fn show_chosen_in_logbook(&mut self) {
        let ids = self.chosen_award_contacts();
        let result = self.show_in_logbook(&ids);
        self.tell(result);
    }
}

/// The texts of the info buttons.
pub const HELP: &[(&str, &str)] = &[
    (
        "Award marks",
        "Tick contacts, and note that you asked the organizer of the award for credit, or that you got it. It is written into the contacts in the fields CREDIT_SUBMITTED and CREDIT_GRANTED, which other programs read too. LoTW fills them in by itself when you load its confirmations.",
    ),
    (
        "Credits",
        "Which awards count this contact already, and for which you have asked. A touch changes it from nothing to submitted, then to granted, and back to nothing.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_the_lists_of_credits() {
        assert_eq!(
            credit_names("DXCC:card&lotw, WAS_BAND ,,IOTA:card"),
            ["DXCC", "WAS_BAND", "IOTA"]
        );
        let both = with("WAS:lotw", "DXCC", Some("card"));
        assert_eq!(both, "WAS:lotw,DXCC:card");
        assert_eq!(with(&both, "was", None), "DXCC:card");
        assert_eq!(with("", "DXCC", Some("")), "DXCC");
    }

    #[test]
    fn a_credit_is_in_one_place() {
        let mut entry = Entry::default();
        entry.set("LOTW_QSL_RCVD", "Y");
        entry.set("QSL_RCVD", "Y");
        assert!(set_mark(&mut entry, "DXCC", Mark::Submitted));
        assert_eq!(entry.get(SUBMITTED), "DXCC:card&lotw");
        assert!(!set_mark(&mut entry, "DXCC", Mark::Submitted));
        entry.set("QSL_RCVD", "");
        assert!(set_mark(&mut entry, "DXCC", Mark::Granted));
        // With what it was asked for.
        assert_eq!(
            (entry.get(SUBMITTED), entry.get(GRANTED)),
            ("", "DXCC:card&lotw")
        );
        assert!(set_mark(&mut entry, "DXCC_BAND", Mark::Submitted));
        assert_eq!(mark_in(&entry, "dxcc"), Mark::Granted);
        assert_eq!(mark_in(&entry, "DXCC_BAND"), Mark::Submitted);
        assert!(set_mark(&mut entry, "DXCC", Mark::Nothing));
        assert_eq!(
            (entry.get(SUBMITTED), entry.get(GRANTED)),
            ("DXCC_BAND:lotw", "")
        );
        assert!(!set_mark(&mut entry, "DXCC", Mark::Nothing));
    }

    #[test]
    fn every_credit_is_there_once() {
        let mut names: Vec<&str> = CREDITS.iter().map(|c| c.0).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), CREDITS.len());
    }
}
