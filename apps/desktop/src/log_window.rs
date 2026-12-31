// SPDX-License-Identifier: MPL-2.0

//! The window with everything the logbook can do besides writing contacts down. What it does is in `log_tools.rs`.

use gpui::{AnyElement, Context, Div, SharedString, Stateful, div, px, relative, rgb};
use perfect_sdr_logbook::fields::{self, Kind};
use perfect_sdr_logbook::{Activity, Count, Online, cabrillo};

use crate::forward::{self, GUIDE, Sent};
use crate::log_tools::*;
use crate::print;
use crate::records::{FileWish, plural};
use crate::station::*;
use crate::tablet::quick_log;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

/// So many fields are shown at once. Whoever looks for one finds it by its name.
const MOST_FIELDS: usize = 40;

/// Lines of a table that has more of them.
const LINES: usize = 10;

/// A part of the window with its name above.
pub fn part(head: Div) -> Div {
    column().flex_none().gap(px(8.0)).child(head)
}

/// Buttons beside each other, in several lines if they do not fit.
pub fn buttons(some: impl IntoIterator<Item = Stateful<Div>>) -> Div {
    div()
        .flex()
        .flex_none()
        .flex_wrap()
        .gap(px(6.0))
        .children(some)
}

impl Station {
    pub fn log_window(&self, cx: &mut Context<Self>) -> Div {
        let tab = self.log.tab.min(TABS.len() - 1);
        if tab == 0 && !self.log.recap.tools {
            return column()
                .p(px(14.))
                .gap(px(14.))
                .children(self.stats_part(cx));
        }
        // Importing is one of the things one does with files, and is chosen there.
        let lit = |i: usize| i == tab || (i == FILES && tab == IMPORT);
        let tabs = TABS.into_iter().enumerate().filter(|t| t.0 != IMPORT);
        let tabs = tabs.map(|(i, name)| {
            button(name, name, lit(i)).on_click(Self::act(cx, move |s| {
                s.log.alone = false;
                s.open_log_tools(i)
            }))
        });
        // A part that was asked for by its name stands alone.
        let tabs = (!self.log.alone).then(|| buttons(tabs.collect::<Vec<_>>()));
        let content = self.log_tool_parts(tab, cx);
        column()
            .px(px(14.0))
            .py(px(12.0))
            .gap(px(16.0))
            .children(tabs)
            .children(content)
    }

    /// What one part of the tools has, each thing with its heading. The window and the page of the logbook show them.
    pub(crate) fn log_tool_parts(&self, tab: usize, cx: &mut Context<Self>) -> Vec<Div> {
        match tab {
            0 => self.stats_part(cx),
            1 => self.fields_part(1, cx),
            2 => self.many_part(cx),
            3 => self.contest_part(cx),
            FILES | IMPORT => self.files_part(tab == IMPORT, cx),
            6 => self.columns_part(cx),
            7 => self.views_part(cx),
            9 => self.new_part(cx),
            10 => self.books_part(cx),
            11 => self.cards_part(cx),
            _ => self.programs_part(cx),
        }
    }

    /// A choice as buttons below its name.
    pub fn choice_part(
        &self,
        label: &'static str,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let chosen = self.option(key);
        let some = Self::entries(key).into_iter().map(|o| {
            let id = SharedString::from(format!("{key} {o}"));
            button(id, o, o == chosen).on_click(Self::act(cx, move |s| s.set_option(key, o)))
        });
        let some: Vec<_> = some.collect();
        part(self.label(label, key, cx)).child(buttons(some))
    }

    /// A field below its name. `help` is the key of its explanation.
    pub fn text_part(
        &self,
        label: &'static str,
        key: &'static str,
        empty: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        column()
            .flex_1()
            .min_w(px(130.0))
            .gap(px(3.0))
            .child(self.label(label, key, cx).text_color(rgb(hue().text_dim)))
            .child(self.field(key, empty, cx))
    }

    pub fn switch_part(&self, key: &'static str, cx: &mut Context<Self>) -> Div {
        row()
            .flex_none()
            .gap(px(10.0))
            .child(checkbox(key, self.is_on(key)).on_click(Self::act(cx, move |s| s.toggle(key))))
            .child(self.label(key, key, cx))
    }

    // Statistics

    pub(crate) fn analysis(
        &self,
        stats: &perfect_sdr_logbook::Stats,
        cx: &mut Context<Self>,
    ) -> (Div, Vec<Div>) {
        let number = |value: String, what: &'static str| {
            column()
                .flex_1()
                .bg(rgb(hue().header))
                .rounded(px(9.))
                .p(px(10.))
                .min_w(px(100.0))
                .child(bold(value).text_size(px(20.0)).line_height(px(26.0)))
                .child(dim(what))
        };
        let numbers = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap(px(12.0))
            .children([
                number(stats.contacts.to_string(), "contacts"),
                number(stats.callsigns.to_string(), "callsigns"),
                number(stats.countries.len().to_string(), "countries"),
                number(stats.continents.len().to_string(), "Continents"),
                number(stats.grids.to_string(), "grid squares"),
                number(stats.confirmed.to_string(), "confirmed"),
            ]);
        let mut words = Vec::new();
        if let Some((first, last)) = &stats.days {
            words.push(format!("From {first} to {last}."));
        }
        if let Some((day, count)) = &stats.best_day {
            words.push(format!("Most on {day}: {count}."));
        }
        let all = self.contacts.len();
        if stats.contacts < all {
            words.push(format!("Only the list, there are {all} in all."));
        }
        let head = column()
            .gap(px(8.))
            .child(numbers)
            .child(dim(words.join(" ")));
        let [cw, phone, data] = stats.groups;
        let groups = [("Morse", cw), ("Voice", phone), ("Data", data)];
        let groups: Vec<Count> = groups.map(|(n, c)| (n.to_string(), c)).into();
        let hours = stats.hours.iter().enumerate();
        let hours: Vec<Count> = hours.map(|(h, n)| (format!("{h:02}"), *n)).collect();

        let tables = [
            ("Bands", &stats.bands),
            ("Kinds", &groups),
            ("Modes", &stats.modes),
            ("Countries", &stats.countries),
            ("Continents", &stats.continents),
            ("Satellites", &stats.satellites),
            ("Contests", &stats.contests),
            ("My callsigns", &stats.own),
            ("Most often", &stats.people),
        ];
        let tables = tables.into_iter().filter(|t| !t.1.is_empty());
        let tables = tables.map(|(name, counts)| {
            column()
                .w(px(if crate::theme::phone() {
                    (self.window.0 - 32.).min(320.)
                } else {
                    ((self.window.0 - 100.).min(960.) / 2.).min(460.)
                }))
                .bg(rgb(hue().header))
                .rounded(px(10.))
                .p(px(12.))
                .gap(px(3.0))
                .child(bold(name))
                .children(bars(name, counts, cx))
        });
        let tables = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap(px(16.0))
            .children(tables.collect::<Vec<_>>());
        (
            head,
            vec![
                part(bold("Hours, UTC")).child(pillars("Hours, UTC", &hours, cx)),
                tables,
            ],
        )
    }

    // All fields

    /// All fields of the contact in so many columns, and one of them open to be changed.
    pub fn fields_part(&self, beside: usize, cx: &mut Context<Self>) -> Vec<Div> {
        let Some(contact) = self.contacts.get(self.contact) else {
            return vec![div().child(dim("There is no contact yet."))];
        };
        let entry = self.entry(&contact.id).unwrap_or_default();
        let find = self.text(FIND).trim().to_uppercase();
        let chosen = self.log.field.as_deref();
        let fits = |name: &str| match find.is_empty() {
            true => !entry.get(name).is_empty() || chosen == Some(name),
            false => name.contains(&find) || fields::label(name).to_uppercase().contains(&find),
        };
        let known = fields::fields().iter().map(|f| (f.name, f.group));
        let own = entry.fields.keys().map(String::as_str);
        let own = own.filter(|n| fields::field(n).is_none());
        let new = chosen.filter(|n| fields::field(n).is_none() && !entry.fields.contains_key(*n));
        let own = own
            .chain(new)
            .map(|n| (n, "Own fields and those of programs"));
        let all: Vec<_> = known.chain(own).filter(|f| fits(f.0)).collect();
        let more = all.len().saturating_sub(MOST_FIELDS * beside);
        let mut lines = Vec::new();
        let mut group = "";
        let mut cells = Vec::new();
        for (name, its_group) in all.into_iter().take(MOST_FIELDS * beside) {
            if its_group != group {
                group = its_group;
                lines.extend(in_columns(&mut cells, beside));
                lines.push(dim(group).pt(px(8.0)).into_any_element());
            }
            match chosen == Some(name) {
                true => {
                    lines.extend(in_columns(&mut cells, beside));
                    lines.push(self.field_editor(name, cx));
                }
                false => cells.push(field_line(name, entry.get(name), cx)),
            }
        }
        lines.extend(in_columns(&mut cells, beside));
        let who = format!("{}, {} {}", contact.call, contact.date, contact.time);
        let words = match find.is_empty() {
            true => "What is filled in. Look for a field to see the others.".into(),
            false if lines.is_empty() => "No field is called that.".into(),
            false if more > 0 => format!("{more} more. Type more of the name."),
            false => String::new(),
        };
        let add = button("add field", "Add", false).on_click(Self::act(cx, Self::add_own_field));
        vec![
            part(self.title(who, "All fields", cx)).child(self.field(
                FIND,
                "Find a field, such as antenna",
                cx,
            )),
            column()
                .flex_none()
                .children(lines)
                .child(dim(words).pt(px(8.0))),
            row()
                .flex_none()
                .items_end()
                .gap(px(8.0))
                .child(self.text_part("A field of your own", NEW_FIELD, "Such as Club number", cx))
                .child(add),
        ]
    }

    fn field_editor(&self, name: &str, cx: &mut Context<Self>) -> AnyElement {
        let kind = fields::field(name).map(|f| f.kind);
        let example = match kind {
            Some(Kind::Date) => "2026-12-24",
            Some(Kind::Time) => "21:47",
            Some(Kind::Number | Kind::Whole) => "A number",
            Some(Kind::Grid) => "Such as JO40",
            _ => "",
        };
        let values = match kind {
            Some(Kind::One(values)) if values.len() <= 14 => values,
            _ => &[],
        };
        let values = values.iter().map(|(value, meaning)| {
            let id = SharedString::from(format!("value {value}"));
            button(id, *meaning, self.text(VALUE) == *value).on_click(Self::act(cx, move |s| {
                s.texts.insert(VALUE, value.to_string());
                s.save_log_field();
            }))
        });
        let values: Vec<_> = values.collect();
        column()
            .flex_none()
            .gap(px(6.0))
            .py(px(8.0))
            .child(
                row()
                    .gap(px(8.0))
                    .child(bold(fields::label(name)))
                    .child(dim(name.to_string())),
            )
            .children((!values.is_empty()).then(|| buttons(values)))
            .child(
                row()
                    .gap(px(8.0))
                    .child(self.field(VALUE, example, cx).flex_1())
                    .child(
                        button("save field", "Save", MAIN)
                            .on_click(Self::act(cx, Self::save_log_field)),
                    )
                    .child(
                        button("leave field", "Cancel", false)
                            .on_click(Self::act(cx, |s| s.log.field = None)),
                    ),
            )
            .into_any_element()
    }

    // Many at once

    fn many_part(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let (ids, find) = (self.log_ids(), self.text("Search").trim());
        let count = plural(ids.len(), "contact");
        let words = match find.is_empty() {
            _ if !self.log.chosen.is_empty() => format!("{count} chosen in the logbook."),
            true => format!("{count} in the list. Search in the logbook to choose fewer."),
            false => format!("{count} in the list, found with \"{find}\"."),
        };
        let change = button("change many", "Change", MAIN);
        let mut all = vec![
            part(self.title("Change a field in all of them", "Change several", cx))
                .child(dim(words))
                .child(
                    row()
                        .flex_wrap()
                        .items_end()
                        .gap(px(10.0))
                        .child(self.text_part("Field", CHANGED, "Such as My antenna", cx))
                        .child(self.text_part("New value, empty clears it", CHANGED_TO, "", cx))
                        .child(change.on_click(Self::act(cx, Self::ask_change_many))),
                ),
            part(bold("Fill in what follows from other fields")).child(buttons([
                button("fill places", "Country and zones", false).on_click(Self::act(cx, |s| {
                    let result = s.fill_places(&s.log_ids(), false);
                    s.tell(result);
                })),
                button("renew places", "Country and zones again", false).on_click(Self::act(
                    cx,
                    |s| {
                        let result = s.fill_places(&s.log_ids(), true);
                        s.tell(result);
                    },
                )),
                button("fill ways", "Distance and direction", false).on_click(Self::act(cx, |s| {
                    let result = s.fill_ways(&s.log_ids());
                    s.tell(result);
                })),
                button(
                    "ask callbook",
                    "Name, grid and more from the callbook",
                    false,
                )
                .on_click(Self::act(cx, |s| s.complete_these(&s.log_ids()))),
            ])),
            part(bold("Cards and online logs")).children(self.many_marks(cx)),
            part(bold("Delete all of them")).child(buttons([button(
                "delete many",
                format!("Delete {count}"),
                false,
            )
            .on_click(Self::act(cx, Self::ask_delete_many))])),
        ];
        if let Some(what) = self.log.can_undo() {
            all.push(
                part(bold("Last change"))
                    .child(dim(what.to_string()))
                    .child(buttons([button("undo many", "Undo", false).on_click(
                        Self::act(cx, |s| {
                            let result = s.undo_many();
                            s.tell(result);
                        }),
                    )])),
            );
        }
        all
    }

    /// Buttons that note for all of them what was sent and received.
    fn many_marks(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let lines = [
            ("Mark as sent", false, true),
            ("Mark as received", true, true),
            ("Mark as not sent", false, false),
        ];
        let lines = lines.map(|(name, received, on)| {
            let places = [None].into_iter().chain(Online::ALL.map(Some));
            let places = places.filter(|p| !received || p.is_none_or(|p| p.received().is_some()));
            let some = places.map(|place| {
                let label = place.map_or("Card", Online::label);
                let id = SharedString::from(format!("{name} {label}"));
                button(id, label, false).on_click(Self::act(cx, move |s| {
                    let result = s.mark_contacts(&s.log_ids(), place, received, on);
                    s.tell(result);
                }))
            });
            let some: Vec<_> = some.collect();
            column()
                .flex_none()
                .gap(px(4.0))
                .child(dim(name))
                .child(buttons(some))
        });
        lines.into()
    }

    // Contests

    /// What is to be sent, and whether the station counts.
    pub fn contest_words(&self, line: &str) -> Vec<AnyElement> {
        let mut words = vec![
            row()
                .flex_none()
                .gap(px(8.0))
                .child(dim("Send"))
                .child(bold(self.next_exchange()))
                .into_any_element(),
        ];
        match self.worked_already(line) {
            Some(twice) => words.push(
                bold(twice)
                    .text_color(rgb(hue().transmit_text))
                    .into_any_element(),
            ),
            None if line.trim().is_empty() => words.push(
                dim("Callsign and what you hear, then Enter. Such as: Q1ABC 59 023")
                    .into_any_element(),
            ),
            None if self.is_contest_line(line) => words.push(dim("New here").into_any_element()),
            None => {}
        }
        words
    }

    fn contest_part(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let runs = self.is_on(RUNS);
        let likely = self.likely_contests().into_iter().map(|(id, name)| {
            button(id, name, false).on_click(Self::act(cx, move |s| {
                s.texts.insert(CONTEST, id.into());
                s.unsaved = true;
            }))
        });
        let likely: Vec<_> = likely.collect();
        let press = match runs {
            true => button("stop contest", "End the contest", false).on_click(Self::act(cx, |s| {
                let result = s.stop_contest();
                s.tell(result);
            })),
            false => button("start contest", "Start", MAIN).on_click(Self::act(cx, |s| {
                let result = s.start_contest();
                s.tell(result);
            })),
        };
        let mut all = vec![
            part(self.title("Contest", "Contest log", cx))
                .child(
                    row()
                        .flex_wrap()
                        .items_end()
                        .gap(px(10.0))
                        .child(self.text_part("Contest", CONTEST, "Such as CQ WW", cx))
                        .child(self.text_part("You send", EXCHANGE, "# is the number", cx))
                        .child(self.text_part("Since, UTC", SINCE, "Now", cx))
                        .child(press),
                )
                .children((!likely.is_empty()).then(|| buttons(likely))),
            self.choice_part("Same station counts again", AGAIN, cx),
        ];
        if runs {
            let tally = self.in_contest(|s| s.tally(now() as i64));
            let mut bands = tally.bands.iter().map(|(band, n)| format!("{band} {n}"));
            let twice = match tally.twice {
                0 => String::new(),
                n => format!(", {n} worked twice"),
            };
            let by_band = bands.by_ref().collect::<Vec<_>>().join(", ");
            let state = [
                format!("{}{twice}", plural(tally.contacts, "contact")),
                by_band,
                format!(
                    "{} in an hour, going by the last ten minutes {}",
                    tally.rates.1, tally.rates.0
                ),
            ];
            let state: Vec<_> = state.into_iter().filter(|s| !s.is_empty()).collect();
            let by_hand = !self.has_receiver_here() || self.quick_by_hand();
            all.insert(
                1,
                part(bold("Next contact"))
                    .child(
                        row()
                            .gap(px(8.0))
                            .child(self.field(HEARD, "Q1ABC 59 023", cx).flex_1())
                            .child(
                                button("add contest line", "Add", MAIN)
                                    .on_click(Self::act(cx, Self::add_contest_line)),
                            ),
                    )
                    .children(by_hand.then(|| {
                        row()
                            .gap(px(10.0))
                            .child(self.text_part("MHz", quick_log::MHZ, "14.200", cx))
                            .child(self.text_part("Mode", quick_log::MODE, "By the band", cx))
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(12.0))
                            .children(self.contest_words(self.text(HEARD))),
                    )
                    .child(dim(state.join(". "))),
            );
        }
        let categories = cabrillo::CATEGORIES.map(|(key, _)| {
            let name = match key {
                "CATEGORY-OPERATOR" => "Operator",
                "CATEGORY-ASSISTED" => "Help by spots",
                "CATEGORY-BAND" => "Bands",
                "CATEGORY-MODE" => "Modes",
                "CATEGORY-POWER" => "Power",
                "CATEGORY-STATION" => "Station",
                _ => "Transmitters",
            };
            self.choice_part(name, key, cx)
        });
        all.push(
            part(self.title("File for the contest", "Contest file", cx))
                .child(
                    row()
                        .flex_wrap()
                        .gap(px(10.0))
                        .child(self.text_part("Your name", OPERATOR, "", cx))
                        .child(self.text_part("Club", CLUB, "", cx))
                        .child(self.text_part("Claimed score", SCORE, "", cx)),
                )
                .children(categories)
                .child(buttons([button("cabrillo", "Save Cabrillo file", MAIN)
                    .on_click(Self::act(cx, |s| s.save_files(Form::Cabrillo)))])),
        );
        all
    }

    // Files

    /// Export, import and backup share one part: one of them is open, and only what it needs is shown.
    pub(crate) fn files_part(&self, import: bool, cx: &mut Context<Self>) -> Vec<Div> {
        let backup = !import && self.log.backup;
        let choice = |id: &'static str,
                      name: &'static str,
                      lit: bool,
                      at: usize,
                      backup: bool,
                      cx: &mut Context<Self>| {
            button(id, name, lit).on_click(Self::act(cx, move |s| {
                s.log.backup = backup;
                // As a page of the logbook it stays one.
                match s.dialog == Some(Dialog::Log) {
                    true => s.open_log_tools(at),
                    false => s.log.tab = at,
                }
            }))
        };
        let choices = buttons([
            choice(
                "files export",
                "Export",
                !import && !backup,
                FILES,
                false,
                cx,
            ),
            choice("files import", "Import", import, IMPORT, false, cx),
            choice("files backup", "Backup", backup, FILES, true, cx),
        ]);
        let mut all = vec![choices];
        all.extend(match (import, backup) {
            (true, _) => self.import_part(cx),
            (_, true) => self.backup_part(cx),
            _ => self.export_part(cx),
        });
        all
    }

    /// Files of the contacts in the list, for other programs, for maps and for activities.
    fn export_part(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let count = self.log_ids_words();
        let group = |name: &'static str, forms: &[Form], cx: &mut Context<Self>| {
            let forms = forms.iter().map(|form| {
                let form = *form;
                button(form.label(), form.label(), false)
                    .on_click(Self::act(cx, move |s| s.save_files(form)))
            });
            column()
                .flex_none()
                .gap(px(4.0))
                .child(dim(name))
                .child(buttons(forms.collect::<Vec<_>>()))
        };
        let activities = [Activity::Pota, Activity::Sota, Activity::Wwff].map(Form::For);
        vec![
            part(self.title("Files for others", "Files for others", cx))
                .child(dim(format!("{count}.")))
                .child(group("Logbook", &[Form::Adif, Form::Xml, Form::Table], cx))
                .child(group("Map", &[Form::Kml, Form::GeoJson], cx))
                .child(group("Activities", &activities, cx)),
        ]
    }

    /// Saving the whole logbook, by hand or by itself, and bringing a saved one back.
    fn backup_part(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let restore = |id: &'static str,
                       name: &'static str,
                       about: &'static str,
                       wish: FileWish,
                       cx: &mut Context<Self>| {
            row()
                .flex_none()
                .flex_wrap()
                .gap(px(10.0))
                .child(
                    button(id, name, false)
                        .flex_none()
                        .on_click(Self::act(cx, move |s| s.file_wish = Some(wish))),
                )
                .child(dim(about).flex_1().min_w(px(220.0)).whitespace_normal())
        };
        vec![
            part(bold("Backup")).child(buttons([button(
                "back up",
                "Back up now",
                MAIN,
            )
            .on_click(Self::act(cx, Self::save_backup))])),
            self.choice_part("By itself", BY_ITSELF, cx),
            part(self.title("Restore", "Bring back a backup", cx))
                .child(restore(
                    "restore",
                    "Bring back what is missing",
                    "Adds contacts that are not there now and changes nothing else.",
                    FileWish::Restore,
                    cx,
                ))
                .child(restore(
                    "restore all",
                    "Make it as it was",
                    "Also undoes changes and deletes newer contacts. The present state is saved in a file before.",
                    FileWish::RestoreExactly,
                    cx,
                )),
        ]
    }

    // Cards and labels

    /// What is done with the cards of the contacts that are chosen, or of all that wait.
    fn cards_part(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let (count, chosen) = self.cards_at_once();
        let words = match (chosen, count) {
            (true, 1) => "1 contact is chosen in the logbook.".to_string(),
            (true, n) => format!("{n} contacts are chosen in the logbook."),
            (_, 0) => "Every contact in the list has its card. Choose contacts in the logbook to make their cards again.".into(),
            (_, 1) => "1 contact in the list still needs a card.".into(),
            (_, n) => format!("{n} contacts in the list still need a card."),
        };
        let faint = |button: Stateful<Div>| button.when(count == 0, |d| d.opacity(0.4));
        let labels = cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
            let result = this.print_labels(cx);
            this.tell(result);
            cx.notify();
        });
        let mut all = vec![
            part(self.title("QSL cards", "Many cards", cx))
                .child(dim(words))
                .child(buttons([
                    faint(button("print cards", "Print", MAIN))
                        .on_click(Self::act(cx, Self::ask_print_cards)),
                    faint(button("save cards", "Save as pictures", false))
                        .on_click(Self::act(cx, Self::ask_save_cards)),
                    faint(button("cards sent", "Mark as sent", false))
                        .on_click(Self::act(cx, Self::ask_mark_cards)),
                ])),
            self.choice_part("Contacts in the list", "Card state", cx),
            self.choice_part("General design", crate::cards::DESIGN, cx).child(buttons([button(
                "card designs",
                "See and change the designs",
                false,
            )
            .on_click(Self::act(cx, |s| {
                s.dialog = None;
                s.show(Screen::Cards);
            }))])),
            part(self.title("Labels for cards", SHEET, cx))
                .child(self.choice_part("Sheet", SHEET, cx))
                .child(
                    row()
                        .items_end()
                        .gap(px(10.0))
                        .child(self.text_part("Labels already used", USED, "0", cx))
                        .child(
                            button("labels", "Print labels", MAIN).on_click(labels),
                        ),
                )
                .child(dim(
                    "For the contacts in the list whose card is still to be made, or those that are chosen there.",
                )),
        ];
        if print::PRINTS {
            let chosen = self.text(PRINTER).to_string();
            let mut names = vec![String::new()];
            names.extend(self.log.printers());
            if !names.contains(&chosen) {
                names.push(chosen.clone());
            }
            let printers = names.into_iter().map(|name| {
                let label = match name.is_empty() {
                    true => "Open the PDF file".to_string(),
                    false => name.clone(),
                };
                let id = SharedString::from(format!("printer {name}"));
                button(id, label, name == chosen).on_click(Self::act(cx, move |s| {
                    s.texts.insert(PRINTER, name.clone());
                    s.unsaved = true;
                }))
            });
            let printers: Vec<_> = printers.collect();
            all.push(
                part(self.title("Cards and labels go to", PRINTER, cx)).child(buttons(printers)),
            );
        }
        all
    }

    // Other programs

    fn programs_part(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let programs = self.log.programs.iter().map(|p| {
            let unknown = p.unknown.join(", ");
            let unknown = (!unknown.is_empty()).then(|| {
                dim(format!(
                    "It also sends what has no place here: {}",
                    raw(unknown)
                ))
            });
            column()
                .child(
                    row()
                        .gap(px(12.0))
                        .child(bold(raw(&p.name)))
                        .child(dim(format!(
                            "{}, last heard {} UTC",
                            plural(p.contacts, "contact"),
                            &clock_at(p.heard)[..5]
                        ))),
                )
                .children(unknown)
        });
        let programs: Vec<_> = programs.collect();
        let none = programs.is_empty() && self.is_on(LISTENS);
        let computer = cfg!(not(any(target_os = "ios", target_os = "android")));
        let elsewhere = !computer || self.is_on(OPEN);
        let mut all = vec![
            part(self.title("From other programs to here", LISTENS, cx))
                .child(self.switch_part(LISTENS, cx))
                .when(computer, |d| d.child(self.switch_part(OPEN, cx)))
                .child(self.switch_part(forward::ADDS, cx))
                .child(dim(self.link_words())),
        ];
        if none || !programs.is_empty() {
            all.push(
                part(bold("Heard since the start"))
                    .children(programs)
                    .children(none.then(|| dim("No program has sent anything yet."))),
            );
        }
        all.push(
            row()
                .flex_none()
                .flex_wrap()
                .gap(px(10.0))
                .child(self.text_part("Ports", LISTEN_ON, "2237 2333 12060", cx))
                .child(self.text_part("Group address", GROUP, "None", cx))
                .when(elsewhere, |d| {
                    d.child(self.text_part("Address to listen at", forward::LISTEN_AT, "All", cx))
                }),
        );
        all.push(self.choice_part("Grid of a received contact", forward::GRID, cx));
        let sent = self.sent_contacts().into_iter().map(sent_line);
        let sent: Vec<_> = sent.collect();
        all.push(
            part(self.title("From here to other programs", forward::SENDS, cx))
                .child(self.switch_part(forward::SENDS, cx))
                .child(dim(self.forward_words()))
                .children(sent)
                .child(row().flex_none().child(self.text_part(
                    "Addresses and ports",
                    forward::TO,
                    "127.0.0.1:12060",
                    cx,
                ))),
        );
        all.push(self.choice_part("Form", forward::FORM, cx));
        let guide = GUIDE.iter().map(|(name, text)| {
            column()
                .child(bold(*name))
                .child(dim(*text).whitespace_normal())
        });
        all.push(part(bold("What to set in the other programs")).children(guide));
        all
    }
}

/// An address with what was sent there.
fn sent_line(sent: Sent) -> Div {
    let words = match &sent.last {
        None => "Nothing sent yet".to_string(),
        Some((when, what)) => format!(
            "{} sent, last at {} UTC: {}",
            sent.count,
            &clock_at(*when)[..5],
            what
        ),
    };
    column()
        .child(
            row()
                .gap(px(12.0))
                .child(bold(raw(format!("{} {}", sent.to, sent.form))))
                .child(dim(words)),
        )
        .children((!sent.problem.is_empty()).then(|| div().child(sent.problem)))
}

/// Lines of so many cells, which are used up.
fn in_columns(cells: &mut Vec<AnyElement>, beside: usize) -> Vec<AnyElement> {
    let mut cells = std::mem::take(cells).into_iter().peekable();
    let mut lines = Vec::new();
    while cells.peek().is_some() {
        let some: Vec<_> = cells.by_ref().take(beside).collect();
        let empty = beside - some.len();
        let some = some.into_iter().map(|c| div().flex_1().min_w_0().child(c));
        let line = div().flex().flex_none().gap(px(20.0)).children(some);
        let line = line.children((0..empty).map(|_| div().flex_1()));
        lines.push(line.into_any_element());
    }
    lines
}

fn field_line(name: &str, value: &str, cx: &mut Context<Station>) -> AnyElement {
    let (id, wanted) = (
        SharedString::from(format!("field {name}")),
        name.to_string(),
    );
    // Days and times are only written in another way.
    let same = matches!(
        fields::field(name).map(|f| f.kind),
        Some(Kind::Date | Kind::Time)
    );
    let meaning = match fields::meaning(name, value) {
        meaning if same => meaning,
        meaning if meaning.is_empty() || meaning == value => raw(value).to_string(),
        meaning => format!("{}, {meaning}", raw(value)),
    };
    row()
        .id(id)
        .flex_none()
        .w_full()
        .min_h(px(tap(30.0)))
        .gap(px(10.0))
        .border_b_1()
        .border_color(rgb(hue().line))
        .cursor_pointer()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(fields::label(name)),
        )
        .child(div().flex_1().min_w_0().truncate().child(meaning))
        .on_click(Station::act(cx, move |s| s.choose_log_field(&wanted)))
        .into_any_element()
}

/// The first counts with a bar for each.
fn bars(group: &'static str, counts: &[Count], cx: &mut Context<Station>) -> Vec<AnyElement> {
    let most = counts.iter().map(|c| c.1).max().unwrap_or(1).max(1);
    let lines = counts.iter().take(LINES).map(|(name, count)| {
        let value = name.clone();
        row()
            .id(SharedString::from(format!("stats {group} {name}")))
            .named(raw(format!("{} {name} {count}", crate::words::t(group))))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(hue().button)))
            .on_click(Station::act(cx, move |s| s.open_bin(group, &value)))
            .h(px(22.0))
            .gap(px(8.0))
            .child(
                div()
                    .w(px(110.0))
                    .flex_none()
                    .truncate()
                    .child(name.clone()),
            )
            .child(
                div().flex_1().min_w_0().child(
                    div()
                        .h(px(8.0))
                        .rounded(px(3.0))
                        .w(relative(*count as f32 / most as f32))
                        .bg(rgb(hue().mark)),
                ),
            )
            .child(div().w(px(46.0)).flex_none().child(count.to_string()))
            .into_any_element()
    });
    let more = counts.len().saturating_sub(LINES);
    let more = (more > 0).then(|| div().child(dim(format!("and {more} more"))));
    lines
        .chain(more.map(IntoElement::into_any_element))
        .collect()
}

/// Counts over time beside each other, with the first and the last name below.
pub(crate) fn pillars(group: &'static str, counts: &[Count], cx: &mut Context<Station>) -> Div {
    let most = counts.iter().map(|c| c.1).max().unwrap_or(1).max(1);
    let high = 70.0;
    let pillars = counts.iter().map(|(name, count)| {
        let value = name.clone();
        // Something is not nothing.
        let height = match count {
            0 => 1.0,
            n => (*n as f32 / most as f32 * high).max(3.0),
        };
        div()
            .id(SharedString::from(format!("{group} {name}")))
            .named(raw(format!("{name} · {count} QSO")))
            .cursor_pointer()
            .on_click(Station::act(cx, move |s| s.open_bin(group, &value)))
            .flex_1()
            .min_w_0()
            .h(px(high))
            .flex()
            .items_end()
            .child(
                div()
                    .w_full()
                    .h(px(height))
                    .rounded_t(px(2.0))
                    .bg(rgb(match count {
                        0 => hue().line,
                        _ => hue().mark,
                    })),
            )
    });
    let end = |c: Option<&Count>| dim(c.map_or(String::new(), |c| c.0.clone()));
    column()
        .flex_none()
        .gap(px(4.0))
        .child(
            row()
                .h(px(high))
                .items_end()
                .gap(px(if counts.len() > 40 { 1. } else { 3. }))
                .children(pillars),
        )
        .child(
            row()
                .justify_between()
                .child(end(counts.first()))
                .child(end(counts.last().filter(|_| counts.len() > 1))),
        )
}
