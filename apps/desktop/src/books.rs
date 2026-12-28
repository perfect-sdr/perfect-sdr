// SPDX-License-Identifier: MPL-2.0

//! Separate logbooks, such as one for a club or an expedition. One of them is open: lists, awards and files are about it,
//! and new contacts go into it.
//!
//! All contacts stay in the same store. Which logbook one is in stands in a field of it, and those without that field are
//! in the first one. So nothing changes for people with only one, and backups and other devices need to know nothing.

use gpui::{Context, Div, SharedString, div, px, rgb};
use perfect_sdr_logbook::{Fields, LOGBOOK};
use serde_json::{Value, json};

use crate::log_window::{buttons, part};
use crate::records::plural;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::{raw, t};

/// The names of those that were made, a line for each.
const OWN: &str = "Own logbooks";
/// Where the name of a new one is typed.
pub const NEW: &str = "New logbook";
/// The one that is there without a name of its own.
pub const FIRST: &str = "Main logbook";
/// Which one is open is a matter of this device.
const OPEN: &str = "Open logbook";
const LONGEST: usize = 40;

pub fn texts() -> impl Iterator<Item = (&'static str, String)> {
    [OWN, NEW].map(|n| (n, String::new())).into_iter()
}

/// The logbook that a contact is in, empty for the first one.
pub fn of(fields: &Fields) -> &str {
    fields.get(LOGBOOK).map_or("", String::as_str)
}

fn shown(name: &str) -> &str {
    match name {
        "" => FIRST,
        name => name,
    }
}

impl Station {
    /// The name of the open one, empty for the first.
    pub fn open_book(&self) -> &str {
        self.config.view.get(OPEN).map_or("", String::as_str)
    }

    pub fn is_here(&self, fields: &Fields) -> bool {
        of(fields) == self.open_book()
    }

    /// All of them with the number of their contacts. The first one is always there.
    pub fn books(&self) -> Vec<(String, usize)> {
        let mut all = vec![(String::new(), 0)];
        let own = self.text(OWN).lines().filter(|l| !l.is_empty());
        all.extend(own.map(|name| (name.to_string(), 0)));
        for (_, fields) in self.store().iter().flat_map(|s| s.all()) {
            let name = of(fields);
            match all.iter_mut().find(|b| b.0 == name) {
                Some(book) => book.1 += 1,
                // Another device can have made it.
                None => all.push((name.into(), 1)),
            }
        }
        all[1..].sort_by_key(|b| b.0.to_lowercase());
        all
    }

    /// What stands beside the list, if another logbook than the first one is open.
    pub fn book_label(&self) -> Option<SharedString> {
        let open = self.open_book();
        (!open.is_empty()).then(|| raw(open))
    }

    /// Opens the first one if the one that was open is gone.
    pub fn forget_missing_book(&mut self) {
        let open = self.open_book();
        if !open.is_empty() && !self.books().iter().any(|b| b.0 == open) {
            self.config.view.remove(OPEN);
        }
    }

    /// The name as it is kept.
    fn book_named(&self, name: &str) -> Result<String, String> {
        let name = name.trim().to_lowercase();
        let all = self.books();
        let same = |b: &&(String, usize)| {
            b.0.to_lowercase() == name || b.0.is_empty() && name == FIRST.to_lowercase()
        };
        match all.iter().find(same) {
            Some(book) => Ok(book.0.clone()),
            None => {
                let names: Vec<&str> = all.iter().map(|b| shown(&b.0)).collect();
                Err(format!("There are these logbooks: {}", names.join(", ")))
            }
        }
    }

    pub fn open_named_book(&mut self, name: &str) -> Result<String, String> {
        let name = self.book_named(name)?;
        if self.changing.is_some() {
            self.clear_form();
        }
        self.log.chosen.clear();
        match name.is_empty() {
            true => self.config.view.remove(OPEN),
            false => self.config.view.insert(OPEN.into(), name.clone()),
        };
        self.unsaved = true;
        self.list_records();
        Ok(format!("{} is open", t(shown(&name))))
    }

    fn keep_books(&mut self, names: Vec<String>) {
        self.texts.insert(OWN, names.join("\n"));
        self.unsaved = true;
    }

    fn own_books(&self) -> Vec<String> {
        let own = self.text(OWN).lines().filter(|l| !l.is_empty());
        own.map(String::from).collect()
    }

    fn new_book_name(&self, name: &str) -> Result<String, String> {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        match name.chars().count() {
            0 => Err("Type a name for the logbook first".into()),
            n if n > LONGEST => Err(format!("A name has up to {LONGEST} letters")),
            _ if self.book_named(&name).is_ok() => Err("There is such a logbook already".into()),
            _ => Ok(name),
        }
    }

    /// Makes a logbook and opens it.
    pub fn add_book(&mut self, name: &str) -> Result<String, String> {
        let name = self.new_book_name(name)?;
        let mut own = self.own_books();
        own.push(name.clone());
        self.keep_books(own);
        self.open_named_book(&name)
    }

    pub fn add_typed_book(&mut self) {
        let name = self.text(NEW).to_string();
        let result = self.add_book(&name);
        if self.tell(result) {
            self.texts.insert(NEW, String::new());
        }
    }

    fn ids_in(&self, book: &str) -> Result<Vec<String>, String> {
        let all = self.store()?.all().filter(|(_, f)| of(f) == book);
        Ok(all.map(|(id, _)| id.to_string()).collect())
    }

    pub fn rename_book(&mut self, name: &str, new: &str) -> Result<String, String> {
        let old = self.book_named(name)?;
        if old.is_empty() {
            return Err("The main logbook keeps its name".into());
        }
        let new = self.new_book_name(new)?;
        let ids = self.ids_in(&old)?;
        if !ids.is_empty() {
            self.fill_many(&ids, "Logbook", |_, entry| entry.set(LOGBOOK, &new))?;
        }
        let mut own = self.own_books();
        own.retain(|n| *n != old);
        own.push(new.clone());
        self.keep_books(own);
        if self.open_book() == old {
            self.open_named_book(&new)?;
        }
        Ok(format!("The logbook is called {new} now"))
    }

    /// Takes an empty one out of the list. Contacts are never deleted this way.
    pub fn remove_book(&mut self, name: &str) -> Result<String, String> {
        let name = self.book_named(name)?;
        if name.is_empty() {
            return Err("The main logbook stays".into());
        }
        if !self.ids_in(&name)?.is_empty() {
            return Err("Move or delete its contacts first".into());
        }
        let mut own = self.own_books();
        own.retain(|n| *n != name);
        self.keep_books(own);
        if self.open_book() == name {
            self.open_named_book(FIRST)?;
        }
        Ok(format!("The logbook {name} is gone"))
    }

    pub fn move_to_book(&mut self, ids: &[String], name: &str) -> Result<String, String> {
        let name = self.book_named(name)?;
        let done = self.fill_many(ids, "Logbook", |_, entry| entry.set(LOGBOOK, &name))?;
        self.log.chosen.clear();
        Ok(done)
    }

    pub fn books_json(&self) -> Value {
        let open = self.open_book();
        let all = self.books().into_iter().map(|(name, count)| {
            json!({"logbook": shown(&name), "contacts": count, "open": name == open})
        });
        json!({"logbooks": all.collect::<Vec<_>>()})
    }

    pub fn books_part(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let open = self.open_book().to_string();
        let all = self.books();
        let chosen = self.chosen_contacts();
        let name_of = |name: &str| match name {
            "" => SharedString::from(FIRST),
            name => raw(name),
        };
        let lines = all.iter().map(|(name, count)| {
            let is_open = *name == open;
            let (go, gone) = (shown(name).to_string(), name.clone());
            let removable = !name.is_empty() && *count == 0;
            row()
                .flex_none()
                .min_h(px(tap(34.0)))
                .gap(px(8.0))
                .border_b_1()
                .border_color(rgb(hue().line))
                .child(div().flex_1().min_w_0().truncate().child(name_of(name)))
                .child(dim(plural(*count, "contact")).flex_none())
                .children(removable.then(|| {
                    let id = SharedString::from(format!("remove logbook {name}"));
                    button(id, "Remove", false).on_click(Self::act(cx, move |s| {
                        let result = s.remove_book(&gone);
                        s.tell(result);
                    }))
                }))
                .child(
                    button(
                        SharedString::from(format!("open logbook {name}")),
                        if is_open { "Is open" } else { "Open" },
                        is_open,
                    )
                    .on_click(Self::act(cx, move |s| {
                        let result = s.open_named_book(&go);
                        s.tell(result);
                    })),
                )
        });
        let lines: Vec<_> = lines.collect();
        let mut parts = vec![
            part(self.title("Logbooks", "Logbooks", cx)).child(column().children(lines)),
            row()
                .flex_none()
                .flex_wrap()
                .items_end()
                .gap(px(8.0))
                .child(self.text_part("One more logbook", NEW, "Such as Club", cx))
                .child(
                    button("add logbook", "Add", MAIN)
                        .on_click(Self::act(cx, Self::add_typed_book)),
                ),
        ];
        if all.len() > 1 && !chosen.is_empty() {
            let others = all.iter().filter(|b| b.0 != open).map(|(name, _)| {
                let (id, to) = (
                    SharedString::from(format!("move to {name}")),
                    shown(name).to_string(),
                );
                button(id, name_of(name), false).on_click(Self::act(cx, move |s| {
                    let result = s.move_to_book(&s.chosen_contacts(), &to);
                    s.tell(result);
                }))
            });
            let others: Vec<_> = others.collect();
            let count = plural(chosen.len(), "contact");
            parts.push(part(bold(format!("Move {count} to"))).child(buttons(others)));
        }
        parts
    }
}

/// The texts of the info buttons.
pub const HELP: &[(&str, &str)] = &[
    (
        "Logbooks",
        "Separate logbooks, such as for a club or an expedition. The open one is what you see and what awards, files and online logs are about, and new contacts go into it. Backups and your other devices have all of them.",
    ),
    (
        NEW,
        "It is empty at first, and is open right away. The contacts of the others stay where they are.",
    ),
];
