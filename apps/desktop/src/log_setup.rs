// SPDX-License-Identifier: MPL-2.0

//! The parts of the logbook window in which one chooses columns, finds contacts, looks at a file before it is taken in,
//! and says what new contacts get.

use gpui::{Context, Div, SharedString, div, px, rgb};
use perfect_sdr_logbook::fields;

use crate::log_form::*;
use crate::log_import::{AS_ME, PLACES as FILL_PLACES, TWICE};
use crate::log_table::*;
use crate::log_window::{buttons, part};
use crate::records::{FileWish, plural};
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

/// So many columns are offered at once. Whoever looks for one finds it by its name.
const OFFERED: usize = 40;
/// So many contacts of a file are shown.
const SHOWN: usize = 12;

impl Station {
    // Columns

    pub fn columns_part(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let layout = self.log_layout();
        let layouts = self.log_layouts().into_iter().map(|l| {
            let (id, name) = (
                SharedString::from(format!("layout {}", l.name)),
                l.name.clone(),
            );
            let button = button(id, l.name.clone(), l.name == layout.name);
            button.on_click(Self::act(cx, move |s| s.choose_log_layout(&name)))
        });
        let layouts: Vec<_> = layouts.collect();
        let there = layout.columns.iter().enumerate().map(|(i, column)| {
            let names = [column.clone(), column.clone(), column.clone()];
            let [left, right, out] = names;
            let step = |id: &str, picture: &'static str, name: &'static str| {
                button(SharedString::from(format!("{id} {column}")), "", false)
                    .px(px(8.0))
                    .child(icon(picture, 14.0, hue().text))
                    .named(name)
            };
            row()
                .flex_none()
                .min_h(px(tap(30.0)))
                .gap(px(6.0))
                .border_b_1()
                .border_color(rgb(hue().line))
                .child(dim(format!("{}", i + 1)).flex_none().w(px(24.0)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(whole_name(column)),
                )
                .child(
                    step("before", "before", "Further to the left")
                        .on_click(Self::act(cx, move |s| s.move_column(&left, false))),
                )
                .child(
                    step("after", "after", "Further to the right")
                        .on_click(Self::act(cx, move |s| s.move_column(&right, true))),
                )
                .child(
                    step("out", "close", "Take out")
                        .on_click(Self::act(cx, move |s| s.toggle_column(&out))),
                )
        });
        let there: Vec<_> = there.collect();
        let find = self.text(FIND_COLUMN).trim().to_uppercase();
        let fits = |name: &str| match find.is_empty() {
            // The fields that people look at most, until somebody looks for another one.
            true => MADE.iter().any(|m| m.0 == name) || is_usual(name),
            false => name.contains(&find) || whole_name(name).to_uppercase().contains(&find),
        };
        let others: Vec<_> = all_columns().filter(|c| fits(c.0)).collect();
        let more = others.len().saturating_sub(OFFERED);
        let others = others.into_iter().take(OFFERED).map(|(name, _)| {
            let id = SharedString::from(format!("column {name}"));
            let on = layout.columns.iter().any(|c| c == name);
            button(id, whole_name(name), on).on_click(Self::act(cx, move |s| s.toggle_column(name)))
        });
        let others: Vec<_> = others.collect();
        let mut keep = vec![
            button("save layout", "Save", MAIN)
                .on_click(Self::act(cx, Self::save_typed_log_layout)),
        ];
        if layout.own {
            let name = layout.name.clone();
            let label = match layout.name.as_str() {
                name if is_made(name) => "As it was".to_string(),
                name => format!("Delete {name}"),
            };
            keep.push(
                button("delete layout", label, false).on_click(Self::act(cx, move |s| {
                    let result = s.delete_log_layout(&name);
                    s.tell(result);
                })),
            );
        }
        let words = match more {
            0 if others.is_empty() => "No field is called that.".into(),
            0 if find.is_empty() => "Look for a field to see all others.".into(),
            0 => String::new(),
            n => format!("{n} more. Type more of the name."),
        };
        vec![
            part(self.title("Layouts", "Columns", cx)).child(buttons(layouts)),
            part(bold(format!(
                "Columns of {}",
                crate::words::t(&layout.name)
            )))
            .child(column().children(there)),
            part(bold("Put in or take out"))
                .child(self.field(FIND_COLUMN, "Find a field, such as antenna", cx))
                .child(buttons(others))
                .child(dim(words)),
            row()
                .flex_none()
                .flex_wrap()
                .items_end()
                .gap(px(8.0))
                .child(self.text_part("Save as a layout of your own", LAYOUT_NAME, "Name", cx))
                .children(keep),
        ]
    }

    // Views and filter

    pub fn views_part(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let chosen = self.log_view().map_or(EVERY.to_string(), |v| v.name);
        let all = self.log_views();
        let own = all.iter().find(|v| v.own && v.name == chosen).cloned();
        let views = all.into_iter().map(|view| {
            let (id, name) = (
                SharedString::from(format!("view {}", view.name)),
                view.name.clone(),
            );
            button(id, view.name.clone(), view.name == chosen)
                .on_click(Self::act(cx, move |s| s.choose_log_view(&name)))
        });
        let views: Vec<_> = views.collect();
        let three = |s: &Self, cx: &mut Context<Self>| {
            CONDITIONS.map(|[field, compare, value]| {
                let sign = s.option(compare);
                let next = Self::entries(compare);
                let at = next.iter().position(|e| *e == sign).unwrap_or(0);
                let after = next[(at + 1) % next.len()];
                row()
                    .flex_none()
                    .flex_wrap()
                    .items_end()
                    .gap(px(8.0))
                    .child(s.text_part("Field", field, "Such as Country", cx))
                    .child(
                        button(compare, sign, false)
                            .min_w(px(110.0))
                            .on_click(Self::act(cx, move |s| s.set_option(compare, after))),
                    )
                    .child(s.text_part("Value", value, "", cx))
            })
        };
        let conditions = three(self, cx);
        let search = self.text("Search").trim().to_string();
        let mut keep =
            vec![button("save view", "Save", MAIN).on_click(Self::act(cx, Self::save_typed_view))];
        if let Some(view) = own {
            let label = format!("Delete {}", view.name);
            keep.push(
                button("delete view", label, false).on_click(Self::act(cx, move |s| {
                    let result = s.delete_log_view(&view.name);
                    s.tell(result);
                })),
            );
        }
        let count = plural(self.contacts_shown().len(), "contact");
        let now = match search.is_empty() {
            true => format!("{count} in the list."),
            false => format!("{count} in the list, found with \"{search}\"."),
        };
        vec![
            part(self.title("Views", "Views and filter", cx)).child(buttons(views)),
            part(bold("Find contacts"))
                .child(
                    row()
                        .flex_none()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(self.text_part("Callsign", OF_CALL, "DL* or Q1ABC", cx))
                        .child(self.text_part("From this day", FROM, "2026-01-01", cx))
                        .child(self.text_part("To this day", TO, "2026-12-31", cx)),
                )
                .children(conditions)
                .child(self.choice_part("What has to fit", JOINED, cx))
                .child(buttons([
                    button("use filter", "Show these", MAIN)
                        .on_click(Self::act(cx, Self::use_filter)),
                    button("clear filter", "Show all", false)
                        .on_click(Self::act(cx, Self::clear_filter)),
                ]))
                .child(dim(now)),
            row()
                .flex_none()
                .flex_wrap()
                .items_end()
                .gap(px(8.0))
                .child(self.text_part("Save the search as a view", VIEW_NAME, "Name", cx))
                .children(keep),
        ]
    }

    // Import

    pub fn import_part(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let choose = |name: &'static str, lit: bool, cx: &mut Context<Self>| {
            let lit: Lit = if lit { MAIN } else { false.into() };
            button("choose file", name, lit)
                .on_click(Self::act(cx, |s| s.file_wish = Some(FileWish::Import)))
        };
        let (Some(arrived), Some(merge)) = (&self.log.arrived, self.import_merge()) else {
            let ways = [
                (
                    "Ham Radio Deluxe",
                    "In its logbook: File, Export, ADIF 3 (ADX) or ADIF 2, all fields. A backup of it (XML) and a database file of HRD Logbook come in as they are too.",
                ),
                (
                    "Log4OM, DXKeeper, Logger32, MacLoggerDX, Wavelog and others",
                    "Export ADIF, with all fields.",
                ),
                (
                    "WSJT-X, JTDX, N1MM",
                    "Their ADIF file, such as wsjtx_log.adi.",
                ),
                (
                    "LoTW, eQSL, QRZ, Club Log",
                    "The ADIF file one can download there.",
                ),
                (
                    "Excel, LibreOffice",
                    "A table saved as CSV, with the names of the fields in its first line.",
                ),
            ];
            let ways = ways
                .map(|(program, how)| column().flex_none().child(bold(program)).child(dim(how)));
            return vec![
                part(self.title("Take over a logbook", "Import", cx)).child(buttons([choose(
                    "Choose a file",
                    true,
                    cx,
                )])),
                column().flex_none().gap(px(10.0)).children(ways),
            ];
        };
        let all = &arrived.arrival.contacts;
        let mut days: Vec<String> = all.iter().map(|c| c.date()).collect();
        days.sort_unstable();
        let number = |count: usize, what: &'static str| {
            column()
                .min_w(px(96.0))
                .child(
                    bold(count.to_string())
                        .text_size(px(20.0))
                        .line_height(px(26.0)),
                )
                .child(dim(what))
        };
        let mut numbers = vec![
            number(all.len(), "in the file"),
            number(merge.new.len(), "new"),
            number(merge.changed.len(), "to be changed"),
            number(merge.same, "there already"),
        ];
        if arrived.arrival.incomplete > 0 {
            numbers.push(number(
                arrived.arrival.incomplete,
                "without callsign or date",
            ));
        }
        let from = format!(
            "{}, {}",
            raw(&arrived.name),
            crate::words::t(arrived.arrival.source.label())
        );
        let span = match (days.first(), days.last()) {
            (Some(first), Some(last)) => format!("From {first} to {last}."),
            _ => String::new(),
        };
        let mut used: Vec<&str> = all
            .iter()
            .flat_map(|c| c.fields.keys().map(String::as_str))
            .collect();
        used.sort_unstable();
        used.dedup();
        let names: Vec<String> = used
            .iter()
            .map(|n| crate::words::t(fields::label(n)).to_string())
            .collect();
        let first = all.iter().take(SHOWN).map(|c| {
            let cell =
                |text: String, wide: f32| div().flex_none().w(px(wide)).truncate().child(text);
            row()
                .flex_none()
                .min_h(px(24.0))
                .gap(px(8.0))
                .whitespace_nowrap()
                .border_b_1()
                .border_color(rgb(hue().line))
                .child(cell(c.date(), 86.0))
                .child(cell(c.time(), 46.0))
                .child(cell(c.get("CALL").into(), 92.0).font_weight(BOLD))
                .child(cell(c.band(), 54.0))
                .child(cell(c.mode().into(), 54.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(raw(c.get("NAME")).to_string()),
                )
        });
        let count = merge.new.len() + merge.changed.len();
        let take = match count {
            0 => "Nothing to import".to_string(),
            n => format!("Import {}", plural(n, "contact")),
        };
        vec![
            part(self.title("What came with the file", "Import", cx))
                .child(dim(format!("{from}. {span}")))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .flex_wrap()
                        .gap(px(12.0))
                        .children(numbers),
                ),
            self.choice_part("Contacts that are there already", TWICE, cx),
            part(bold("Complete what is missing"))
                .child(self.switch_part(FILL_PLACES, cx))
                .child(self.switch_part(AS_ME, cx)),
            buttons([
                button("take import", take, MAIN).on_click(Self::act(cx, Self::take_import)),
                choose("Another file", false, cx),
                button("leave import", "Cancel", false).on_click(Self::act(cx, |s| {
                    s.log.arrived = None;
                    s.dialog = None;
                })),
            ]),
            part(bold("The first contacts")).child(column().children(first.collect::<Vec<_>>())),
            part(bold(format!("Fields in the file: {}", names.len()))).child(dim(names.join(", "))),
        ]
    }

    // New contacts

    pub fn new_part(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let given = self.given_fields().into_iter().map(|(name, value)| {
            let id = SharedString::from(format!("given {name}"));
            let shown = raw(fields::meaning(&name, &value)).to_string();
            row()
                .flex_none()
                .min_h(px(tap(30.0)))
                .gap(px(8.0))
                .border_b_1()
                .border_color(rgb(hue().line))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(fields::label(&name)),
                )
                .child(div().flex_1().min_w_0().truncate().child(shown))
                .child(
                    close(id)
                        .named("Take out")
                        .on_click(Self::act(cx, move |s| {
                            let result = s.give_field(&name, "");
                            s.tell(result);
                        })),
                )
        });
        let given: Vec<_> = given.collect();
        let likely = [
            ("QSL_SENT", "R", "Card for everybody"),
            ("QSL_SENT_VIA", "B", "Cards through the bureau"),
            ("QSLMSG", "Tnx QSO, 73", "Words on the card"),
            ("PROP_MODE", "F2", "Shortwave by the F2 layer"),
        ];
        let likely = likely.map(|(name, value, label)| {
            button(name, label, false).on_click(Self::act(cx, move |s| {
                let result = s.give_field(name, value);
                s.tell(result);
            }))
        });
        let mine = button("my station", "Callsign, place and equipment", false)
            .on_click(Self::act(cx, |s| s.open_settings("Station")));
        vec![
            part(self.title("In every new contact", "New contacts", cx))
                .child(self.switch_part(PLACES, cx))
                .child(self.switch_part(MINE, cx))
                .child(self.switch_part(SOLAR, cx))
                .child(self.switch_part(ENDS, cx))
                .child(self.switch_part(crate::log_sound::KEEP, cx))
                .child(buttons([mine])),
            part(self.title("The same value in all of them", GIVEN_FIELD, cx))
                .child(column().children(given))
                .child(
                    row()
                        .flex_none()
                        .flex_wrap()
                        .items_end()
                        .gap(px(8.0))
                        .child(self.text_part("Field", GIVEN_FIELD, "Such as My radio", cx))
                        .child(self.text_part("Value", GIVEN_VALUE, "", cx))
                        .child(
                            button("give field", "Add", MAIN)
                                .on_click(Self::act(cx, Self::give_typed)),
                        ),
                )
                .child(buttons(likely)),
        ]
    }
}
