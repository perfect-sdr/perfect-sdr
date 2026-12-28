// SPDX-License-Identifier: MPL-2.0

//! Countries, callsigns that the person knows better, and the lists of users and members, for other programs. They are a
//! part of the tool `lookup`.

use perfect_sdr_entity::{Proof, Proofs, Roster};
use serde_json::{Value, json};

use super::{Given, find};
use crate::country_data::{ORDER, ORDERS, SHOWN_CHOICES};
use crate::station::Station;

/// The arguments that make `lookup` do something else than to look up a callsign.
const OWN: [&str; 6] = [
    "countries",
    "special",
    "load_list",
    "country_file",
    "confirmed_by",
    "lists",
];

impl Station {
    /// The answer, if one of these arguments is given.
    pub(super) fn countries_command(&mut self, given: &Given) -> Result<Option<Value>, String> {
        if !OWN.iter().any(|name| given.0.contains_key(*name)) {
            return Ok(None);
        }
        // Everything is read before anything is done.
        given.truth("lists")?;
        let shown = given.text("countries_shown")?;
        let shown = shown.map(|s| find("choice", &s, SHOWN_CHOICES, |c| c).copied());
        let shown = shown.transpose()?;
        let list = given.text("load_list")?;
        let list = list.map(|l| find("list", &l, Roster::ALL, |r| r.label()));
        let list = list.transpose()?;
        let proofs = given.text("confirmed_by")?;
        let proofs = proofs.map(|all| {
            let named = |t: &str| find("proof", t.trim(), Proof::ALL, |p| p.label());
            let all = all.split(',').filter(|t| !t.trim().is_empty()).map(named);
            all.collect::<Result<Vec<_>, _>>()
                .map(|all| Proofs::of(&all))
        });
        let proofs = proofs.transpose()?;
        let special = given.get("special", "an object", |v| v.is_object().then(|| v.clone()))?;
        match given.text("country_file")?.as_deref() {
            None => {}
            Some("newest") => self.renew_countries(),
            Some("before") => match self.former_country_file() {
                Some(_) => self.use_former_countries(),
                None => return Err("There is no country file from before".into()),
            },
            Some(_) => return Err("country_file is newest or before".into()),
        }
        if let Some(proofs) = proofs {
            self.set_proofs(proofs);
        }
        if let Some(special) = special {
            self.special_command(&special)?;
        }
        if let Some(list) = list {
            self.load_roll(list)?;
        }
        if let Some(wanted) = given.text("countries")? {
            let wanted = match wanted.trim() {
                all if all.eq_ignore_ascii_case("all") => "",
                other => other,
            };
            let shown = shown.unwrap_or(SHOWN_CHOICES[0]);
            let order = given.text("order")?;
            let order = order.map(|o| find("order", &o, ORDERS, |o| o).copied());
            let order = order.transpose()?.unwrap_or(self.option(ORDER));
            let all = self.countries_like(wanted, shown, order);
            let all: Vec<Value> = all.iter().map(|l| self.country_json(l)).collect();
            return Ok(Some(json!({"countries": all})));
        }
        let mut state = self.special_json();
        state["lists"] = self.members_json();
        state["confirmed_by"] = self.text(crate::members::PROOFS).into();
        Ok(Some(state))
    }
}
