// SPDX-License-Identifier: MPL-2.0

//! Awards for other programs: everything that the screen can do.

use perfect_sdr_entity::{Award, Class, Filter, List, MODES, Proof, Proofs, Row, band_name};
use serde_json::{Map, Value, json};

use super::{Given, Tool, find, tool};
use crate::award_lists::{
    CONTACT_COLUMNS, CONTACTS, EACH_CHOICES, LIST, MATRIX, PARTS, Sort, THING_COLUMNS, TOTALS,
    Thing, View, day_words, letter,
};
use crate::award_marks::Mark;
use crate::award_reports::Form;
use crate::awards::{self, ALL, SHOWN, SHOWN_CHOICES, VIEW, day_of, folder};
use crate::station::{Screen, Station};

/// Lines in an answer if no other number is asked for.
const USUAL: usize = 1000;

const ACTIONS: &[&str] = &[
    "show",
    "submitted",
    "granted",
    "unmark",
    "undo",
    "credits",
    "save",
    "cards",
    "logbook",
    "read",
    "try",
    "write",
    "delete",
    "import",
    "give",
    "up",
    "down",
    "hide",
    "unhide",
    "usual order",
];

pub const TOOL: Tool = tool(
    "awards",
    false,
    "What the logbook has of awards such as DXCC, WAS, WAZ, VUCC, IOTA, POTA, SOTA, WWFF and DLD, and own ones. Without \
     award it lists all of them with worked, confirmed and needed. With award it has the table of totals (rows: Mixed, \
     kinds of modes, single modes, bands), and the part that is asked for: the list of things, the contacts, or the \
     matrix by mode and band. Counts the contacts of the callsign in the option Logged as. It also marks contacts as \
     submitted or granted, saves files, and changes own awards.",
    &[
        ("award", "string", "Id or short name, for example dxcc"),
        (
            "action",
            "string",
            "show (default); submitted, granted or unmark (writes CREDIT_SUBMITTED and CREDIT_GRANTED of contacts, for \
             the credit of row), undo (the last marks); credits (what is noted in the contact given with contacts, \
             changed with credit and mark); save (what part shows, as a file in the documents folder, see format); \
             cards (ticks contacts for QSL cards), logbook (shows contacts there); read (the file of an award), try \
             (counts with the file in definition without saving it), write (saves definition as an own award with the \
             id in award), delete (an own award), import (the file at path), give (saves the file of an award for \
             others); up, down, hide, unhide (the award in the list), usual order",
        ),
        (
            "band",
            "string",
            "Only contacts on this band, for example 20 m, or Satellite",
        ),
        (
            "mode",
            "string",
            "Only Phone, CW, Digital or a single mode such as FT8",
        ),
        (
            "from",
            "string",
            "First day, as 2026, 2026-05 or 2026-05-24. The same year in from and to is that year",
        ),
        ("to", "string", "Last day, in the same way"),
        (
            "proofs",
            "string",
            "What counts as confirmed instead of what the award says: card, LoTW, eQSL, DCL with commas between",
        ),
        (
            "current_only",
            "boolean",
            "Leaves out countries that were deleted from the DXCC list",
        ),
        (
            "row",
            "string",
            "The line of the totals that the rest is about, such as CW or 20 m. Default Mixed",
        ),
        (
            "part",
            "string",
            "List (default), Totals, Contacts, Matrix, or Map, which is the list with the places on the screen",
        ),
        (
            "lines",
            "string",
            "All (default), Worked, Confirmed, Need QSL, Missing, Not submitted, Submitted or Granted",
        ),
        (
            "thing",
            "string",
            "Only contacts for this country (DXCC number), zone, grid and so on",
        ),
        (
            "each",
            "string",
            "For contacts: All contacts (default), Oldest of each or Newest of each",
        ),
        ("find", "string", "Only lines with these words"),
        (
            "sort",
            "string",
            "The column to sort by, such as Name, Prefix, State, First, Callsign. A minus in front turns it round",
        ),
        ("limit", "number", "Most lines to return, default 1000"),
        (
            "contacts",
            "string",
            "Ids of contacts with commas between, for marks, cards, logbook, save and credits. all takes those of part \
             Contacts",
        ),
        (
            "credit",
            "string",
            "For credits: a credit of ADIF such as DXCC_BAND",
        ),
        ("mark", "string", "For credits: Submitted, Granted or None"),
        (
            "format",
            "string",
            "For save: CSV, Text, Excel, PDF, ADIF, ADIF as XML or Cabrillo",
        ),
        (
            "definition",
            "string",
            "For try and write: the file of an award in TOML. read shows one as an example",
        ),
        ("path", "string", "For import"),
        ("show", "boolean", "Also open it on the screen"),
        (
            "load_names",
            "string",
            "Load the names of IOTA, POTA, SOTA or WWFF from the program, up to 25 MB",
        ),
        (
            "renew",
            "boolean",
            "Load the newest country file and read own award files again",
        ),
    ],
);

impl Station {
    pub(super) fn awards_command(&mut self, given: &Given) -> Result<Value, String> {
        let action = given.text("action")?.unwrap_or("show".into());
        let action = *find("action", &action, ACTIONS, |a| a)?;
        let filter = awards_filter(given)?;
        let list = given.text("load_names")?;
        let list = list
            .map(|l| find("list", &l, List::ALL, |l| l.label()))
            .transpose()?;
        // Everything is looked at before anything is done.
        let lines = given.text("lines")?.unwrap_or(ALL.into());
        let lines = *find("choice", &lines, SHOWN_CHOICES, |l| l)?;
        let part = given.text("part")?.unwrap_or(LIST.into());
        let part = *find("part", &part, PARTS, |p| p)?;
        let each = given.text("each")?.unwrap_or(EACH_CHOICES[0].into());
        let each = *find("choice", &each, EACH_CHOICES, |e| e)?;
        let sort = sort_of(&given.text("sort")?.unwrap_or_default(), part)?;
        let show = given.truth("show")? == Some(true);
        let limit = given.whole("limit")?.unwrap_or(USUAL);
        let (row, find_words) = (given.text("row")?, given.text("find")?);
        let thing = given.text("thing")?.map(|t| t.trim().to_uppercase());
        let id = given.text("award")?;
        let contacts = given.text("contacts")?;

        for text in ["credit", "mark", "format", "definition", "path"] {
            given.text(text)?;
        }

        // What needs no award that is there.
        let needed = |what: &str| given.text(what)?.ok_or(format!("{action} needs {what}"));
        let done = match action {
            "undo" => Some(self.undo_award_marks()?),
            "usual order" => {
                self.usual_award_order();
                Some("The awards are in their usual order".into())
            }
            "import" => Some(self.import_award(std::path::Path::new(&needed("path")?))?),
            "try" => {
                let name = id.as_deref().unwrap_or("trial");
                let words = self.try_award(name, &needed("definition")?)?;
                return Ok(json!({ "trial": words }));
            }
            "write" => {
                let id = id
                    .clone()
                    .ok_or("write needs award, the name of its file")?;
                Some(self.save_own_award(&id, &needed("definition")?)?)
            }
            "credits" => return self.credits_command(given, &needed("contacts")?),
            _ => None,
        };
        if let Some(done) = done {
            return Ok(json!({ "done": done }));
        }

        if given.truth("renew")? == Some(true) {
            self.renew_awards();
            self.renew_countries();
        }
        if let Some(list) = list {
            self.load_names(list)?;
        }
        let Some(id) = id else {
            if action != "show" {
                return Err(format!("{action} needs award"));
            }
            if show {
                self.show(Screen::Awards);
                self.set_option(VIEW, awards::OVERVIEW);
            }
            return Ok(self.awards_state(filter));
        };
        let all = self.awards();
        let award = all.0.iter().find(|a| a.short.eq_ignore_ascii_case(&id));
        let award = match (award, action) {
            (Some(award), _) => award,
            // A file with a mistake can be read and deleted too.
            (None, "delete" | "read")
                if all.1.iter().any(|w| w.starts_with(&format!("{id}.toml"))) =>
            {
                return match action {
                    "read" => Ok(json!({"definition": self.award_text(&id)?})),
                    _ => Ok(json!({"done": self.delete_own_award(&id)?})),
                };
            }
            _ => find("award", &id, &all.0, |a| &a.id)?,
        };
        let done = match action {
            "read" => {
                return Ok(json!({
                    "award": award.id, "source": self.award_source(&award.id).label(),
                    "definition": self.award_text(&award.id)?,
                }));
            }
            "delete" => Some(self.delete_own_award(&award.id)?),
            "give" => {
                let (words, path) = self.export_award(&award.id)?;
                return Ok(json!({"done": words, "path": path}));
            }
            "up" | "down" => {
                self.move_award(&award.id, action == "up");
                Some(format!("{} has moved", award.short))
            }
            "hide" | "unhide" => {
                self.hide_award(&award.id, action == "hide");
                Some(match action {
                    "hide" => format!("{} is hidden", award.short),
                    _ => format!("{} is in the list", award.short),
                })
            }
            _ => None,
        };
        if let Some(done) = done {
            return Ok(json!({ "done": done }));
        }

        let rows = self.award_rows(award, filter);
        let row = match row {
            Some(row) => find("row", &row, rows.iter(), |r| &r.label)?.clone(),
            None => rows[0].clone(),
        };
        let view = View {
            row: row.label.clone(),
            shown: lines,
            thing,
            each,
            find: find_words.unwrap_or_default().trim().into(),
            sort,
            ..View::new(filter)
        };
        let ids = match contacts.as_deref() {
            None => Vec::new(),
            Some(all) if all.eq_ignore_ascii_case(ALL) => {
                let list = self.award_contacts(award, &view);
                let mut ids: Vec<String> = Vec::new();
                for made in list.iter().filter(|m| !m.id.is_empty()) {
                    if !ids.contains(&made.id) {
                        ids.push(made.id.clone());
                    }
                }
                ids
            }
            Some(all) => self.known_ids(all)?,
        };
        if matches!(
            action,
            "submitted" | "granted" | "unmark" | "cards" | "logbook"
        ) && ids.is_empty()
        {
            return Err(format!("{action} needs contacts, and there are none"));
        }
        let done = match action {
            "submitted" => Some(self.mark_award(award, &row.filter, &ids, Mark::Submitted)?),
            "granted" => Some(self.mark_award(award, &row.filter, &ids, Mark::Granted)?),
            "unmark" => Some(self.mark_award(award, &row.filter, &ids, Mark::Nothing)?),
            "cards" => Some(self.cards_for(&ids)?),
            "logbook" => Some(self.show_in_logbook(&ids)?),
            "save" => {
                let form = find("format", &needed("format")?, Form::ALL, |f| f.label())?;
                let (words, path) = self.write_award(award, &view, part, form, &ids)?;
                return Ok(json!({"done": words, "path": path}));
            }
            _ => None,
        };
        if show {
            self.show_award_view(award, &view, part);
        }
        let mut state = self.award_state(award, &view, part, limit);
        if let Some(done) = done {
            state["done"] = done.into();
        }
        Ok(state)
    }

    fn known_ids(&self, all: &str) -> Result<Vec<String>, String> {
        let ids = all.split(',').map(str::trim).filter(|i| !i.is_empty());
        let known = |id: &str| match self.entry(id) {
            Some(_) => Ok(id.to_string()),
            None => Err(format!("There is no contact with the id \"{id}\"")),
        };
        ids.map(known).collect()
    }

    fn credits_command(&mut self, given: &Given, contacts: &str) -> Result<Value, String> {
        let ids = self.known_ids(contacts)?;
        let id = ids.first().ok_or("credits needs contacts")?.clone();
        let credit = given.text("credit")?;
        let mark = given.text("mark")?;
        let done = match (credit, mark) {
            (None, None) => None,
            (Some(credit), Some(mark)) => {
                let mark = find("mark", &mark, Mark::ALL, |m| m.label())?;
                let all = self.credits_of(&id);
                let credit = find("credit", &credit, &all, |c| &c.name)?.name.clone();
                Some(self.set_credit(&id, &credit, mark)?)
            }
            _ => return Err("To change a credit, give both credit and mark".into()),
        };
        let all = self.credits_of(&id);
        let all = all
            .iter()
            .map(|c| json!({"credit": c.name, "name": c.label, "mark": c.mark.label()}));
        Ok(json!({"contact": id, "credits": all.collect::<Vec<_>>(), "done": done}))
    }

    /// Puts what a call asked for on the screen.
    fn show_award_view(&mut self, award: &Award, view: &View, part: &'static str) {
        self.choose_award(&award.id);
        self.look_at_row(&view.row);
        self.set_option(crate::award_lists::PART, part);
        self.set_option(SHOWN, view.shown);
        self.set_option(crate::award_lists::EACH, view.each);
        self.set_option(awards::BAND, view.base.band.unwrap_or(ALL));
        let mode = view.base.class.map(Class::label).or(view.base.mode);
        self.set_option(awards::MODE, mode.unwrap_or(ALL));
        self.set_award_days(&day_words(view.base.from), &day_words(view.base.to));
        self.awards.proofs = view.base.proofs;
        self.awards.current_only = view.base.current_only;
        self.awards.look.thing = view.thing.clone();
        self.awards.look.sorts = [view.sort; 2];
        self.texts
            .insert(crate::award_lists::FIND, view.find.clone());
        self.show(Screen::Awards);
    }

    fn award_json(&self, award: &Award, filter: Filter) -> Value {
        let tally = self.tally(award, filter);
        let scores: Vec<Value> = tally
            .scores
            .iter()
            .map(|s| json!({"band": s.band, "worked": s.worked, "confirmed": s.confirmed, "need": s.need}))
            .collect();
        json!({
            "id": award.id, "name": award.name, "short": award.short, "scores": scores,
            "reached": tally.is_done(award), "missing": tally.missing.len(),
            "source": self.award_source(&award.id).label(), "hidden": self.is_award_hidden(&award.id),
        })
    }

    fn awards_state(&self, filter: Filter) -> Value {
        let all = self.awards();
        let list = |l: List| {
            json!({"name": l.label(), "entries": self.names_of(l).map(|n| n.len()),
                "loading": self.is_loading_names() == Some(l)})
        };
        json!({
            "overview": self.award_overview_json(),
            "awards": all.0.iter().map(|a| self.award_json(a, filter)).collect::<Vec<_>>(),
            "problems": all.1,
            "own_award_files": folder(),
            "lists": List::ALL.map(list),
            "country_file": self.country_file_words(),
            "years": self.award_years(),
            "undo": self.award_undo(),
        })
    }

    fn award_state(&self, award: &Award, view: &View, part: &str, limit: usize) -> Value {
        let mut state = self.award_json(award, view.base);
        let proofs: Vec<&str> = self.proof_labels(award, view.base.proofs);
        state["about"] = json!(award.about);
        state["rules"] = json!(award.link);
        state["proofs"] = json!(proofs);
        let rows = self.award_rows(award, view.base);
        state["totals"] = rows.iter().map(row_json).collect();
        state["row"] = json!(view.row);
        let (lines, count): (Vec<Value>, usize) = match part {
            TOTALS => (Vec::new(), rows.len()),
            CONTACTS => {
                let list = self.award_contacts(award, view);
                let one = |m: &crate::award_lists::Made| {
                    json!({
                        "contact": m.id, "date": m.date(), "utc": m.time(), "call": m.call, "band": m.band,
                        "mode": m.mode, "key": m.key, "name": m.name, "confirmed_by": m.proof_words(),
                        "status": m.state(),
                    })
                };
                (list.iter().take(limit).map(one).collect(), list.len())
            }
            MATRIX => {
                let matrix = self.award_matrix(award, view);
                state["columns"] = json!(matrix.columns);
                let one = |l: &crate::award_lists::Line| {
                    let cells: Vec<&str> = l.cells.iter().map(|c| c.map_or("", letter)).collect();
                    json!({"key": l.key, "prefix": l.prefix, "name": l.name, "cells": cells})
                };
                let lines = matrix.lines.iter().take(limit).map(one).collect();
                (lines, matrix.lines.len())
            }
            _ => {
                let list = self.award_things(award, view);
                let tally = self.tally(award, self.row_named(award, view.base, &view.row).filter);
                let one = |thing: &Thing| {
                    let cells = tally.items.get(&thing.key).into_iter().flatten();
                    let cells = cells.filter(|c| thing.bands.contains(c.0));
                    let bands: Map<String, Value> = cells
                        .map(|(band, c)| {
                            let cell = json!({
                                "status": crate::award_lists::state(c.status, c.stage), "contact": c.contact,
                                "contacts": c.contacts,
                            });
                            (band.to_string(), cell)
                        })
                        .collect();
                    json!({
                        "key": thing.key, "prefix": thing.prefix, "name": thing.name, "status": thing.state(),
                        "place": self.place_of_thing(award, thing),
                        "contacts": thing.contacts.len(), "first": day_words(thing.first),
                        "last": day_words(thing.last), "bands": bands,
                    })
                };
                (list.iter().take(limit).map(one).collect(), list.len())
            }
        };
        if part != TOTALS {
            state["lines"] = json!(lines);
            state["lines_in_all"] = json!(count);
        }
        state
    }

    fn proof_labels(&self, award: &Award, proofs: Option<Proofs>) -> Vec<&'static str> {
        let proofs = proofs.unwrap_or(Proofs::of(&award.confirm));
        proofs.iter().map(Proof::label).collect()
    }
}

fn row_json(row: &Row) -> Value {
    let t = &row.totals;
    json!({
        "row": row.label, "worked": t.worked, "confirmed": t.confirmed, "need_qsl": t.need_qsl,
        "missing": t.missing, "not_submitted": t.not_submitted, "submitted": t.submitted, "granted": t.granted,
        "need": row.need,
    })
}

fn awards_filter(given: &Given) -> Result<Filter, String> {
    let band = given.text("band")?;
    let band = band.map(|b| find("band", &b, awards::bands(), |b| b));
    let mode = given.text("mode")?;
    let mode = mode.map(|m| find("mode", &m, awards::modes(), |m| m));
    let mode = mode.transpose()?;
    let class = mode.and_then(Class::named);
    let proofs = given.text("proofs")?.map(|all| {
        let all = all.split(',').filter(|p| !p.trim().is_empty());
        let proofs = all.map(|p| find("confirmation", p, Proof::ALL, |p| p.label()));
        proofs.collect::<Result<Vec<_>, _>>()
    });
    let day = |name, last| day_of(&given.text(name)?.unwrap_or_default(), last);
    Ok(Filter {
        band: band.transpose()?.and_then(band_name),
        class,
        mode: mode.filter(|m| class.is_none() && MODES.contains(m)),
        from: day("from", false)?,
        to: day("to", true)?,
        proofs: proofs.transpose()?.map(|p| Proofs::of(&p)),
        current_only: given.truth("current_only")? == Some(true),
        part: None,
    })
}

fn sort_of(words: &str, part: &str) -> Result<Sort, String> {
    if words.trim().is_empty() {
        return Ok(Sort::default());
    }
    let (down, name) = match words.trim().strip_prefix('-') {
        Some(name) => (true, name),
        None => (false, words),
    };
    let columns = match part {
        CONTACTS => CONTACT_COLUMNS,
        _ => THING_COLUMNS,
    };
    let column = find("column", name, columns, |c| c.0)?.0;
    Ok(Sort { column, down })
}
