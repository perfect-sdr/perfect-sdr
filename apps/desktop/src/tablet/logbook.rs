// SPDX-License-Identifier: MPL-2.0

//! The logbook: all contacts as a table, the chosen one with its card and its place on the map beside it.

use std::rc::Rc;

use gpui::{Context, Div, SharedString, Stateful, div, px, rgb, uniform_list};
use perfect_sdr_logbook::Online;

use super::*;
use crate::borders::{Border, Part};
use crate::chart::SWITCHES;
use crate::log_detail::{CARD, MAP, OVERVIEW};
use crate::log_table::{heading, is_number, whole_name};
use crate::own::{LOGGED_AS, OF_CONTACT};
use crate::phone::log::{OF_ME, joined};
use crate::reader::Rows;
use crate::records::{Contact, FileWish, plural};
use crate::screen::mhz;
use crate::windows::{Inside, Module};
use crate::words::prelude::*;
use crate::words::raw;
use crate::world::{FACE, FACES};

/// Height of a line of the table.
fn table_height() -> f32 {
    sized(46.0, 27.0)
}
/// Height of the line that says when somebody was last heard.
const KNOWN: f32 = 46.0;
/// Width of the details beside the table on a tablet that lies on its side.
const DETAILS: f32 = 400.0;
/// Width of the ticks in front of the lines.
fn tick_width() -> f32 {
    sized(40.0, 28.0)
}

/// Parts of the details as [`crate::log_detail::PARTS`] has them.
const DETAIL_PARTS: [usize; 7] = [0, 1, 2, 3, 4, CARD, MAP];

/// The logbook as it is offered while nothing is in it.
const EMPTY: &str = "No contacts yet. Write the first one, or press Import to take over the logbook of another program.";

impl Station {
    pub(super) fn logbook_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.tablet.contact_map {
            return vec![self.whole_map(cx)];
        }
        // Other parts of the app begin a contact by going into its first field, or change one.
        if self.changing.is_some() || self.editing.is_some_and(crate::log_form::belongs) {
            self.tablet.writing = true;
        }
        let writing = self.tablet.writing;
        if let Some(tab) = self.log_tool().filter(|_| !writing) {
            return self.log_tool_page(tab, cx);
        }
        {
            use crate::log_parts::Part;
            match self.logbook_part() {
                _ if writing => {}
                Part::Callbook => return self.callbook_page(cx),
                part @ (Part::Statistics | Part::Files) => return self.log_more_page(part, cx),
                _ => {}
            }
        }
        let upright = self.is_upright();
        let head = self.log_head(cx);
        let quick = (!writing).then(|| self.quick_card(cx));
        let table = self.log_table(cx);
        // Below the table there is room for more on a wide screen.
        let below = desk() || upright;
        // Nothing is chosen while there is nothing.
        let details =
            !writing && self.is_on(crate::log_table::DETAILS) && !self.contacts.is_empty();
        let mut body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)));
        body = match (writing, below) {
            // The keyboard takes the lower half.
            (true, _) if upright => body.flex_col().child(self.write_card(cx)).child(table),
            (true, _) => body.child(table).child(self.write_card(cx)),
            (_, true) => {
                let border = details.then(|| self.border(Border::Part(Part::Details), cx));
                let body = body.flex_col().gap(px(0.0)).child(table).children(border);
                body.children(details.then(|| self.detail_card(cx)))
            }
            _ => body
                .child(table)
                .children(details.then(|| self.detail_card(cx))),
        };
        let mut page = vec![head.into_any_element()];
        page.extend(quick.map(IntoElement::into_any_element));
        page.push(body.into_any_element());
        let spots = self.spots_below(crate::cluster::list::BELOW_LOG, cx);
        page.extend(spots.map(|s| {
            s.mx(px(tight(12.0)))
                .mt(px(0.0))
                .mb(px(tight(12.0)))
                .into_any_element()
        }));
        page
    }

    /// The statistics or the files, in place of the contacts like the other pages under More.
    fn log_more_page(
        &mut self,
        part: crate::log_parts::Part,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if part == crate::log_parts::Part::Files {
            return self.log_files_page(cx);
        }
        let head = self.page_head("\u{2039} Logbook", Screen::Logbook, part.label(), cx);
        let (content, width) = (self.stats_part(cx), 1020.0);
        let page = column()
            .id("logbook more")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                card()
                    .flex_none()
                    .w_full()
                    .max_w(px(width))
                    .gap(px(16.0))
                    .text_size(px(normal()))
                    .children(content),
            );
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .child(self.scrolls("logbook more", page, cx));
        vec![head.into_any_element(), body.into_any_element()]
    }

    pub(super) fn log_search(&self, narrow: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let editing = self.editing == Some("Search");
        let is_empty = self.text("Search").is_empty();
        let empty = if narrow {
            "Search"
        } else {
            "Search, or type country:italy band:20m"
        };
        row()
            .id("Search")
            .relative()
            .flex_shrink(1.0)
            .w(px(wide(300.0)))
            .min_w(px(wide(90.0)))
            .h(px(tight(44.0)))
            .px(px(tight(14.0)))
            .gap(px(tight(8.0)))
            .rounded(px(tight(12.0)))
            .bg(rgb(hue().header))
            .overflow_hidden()
            .cursor_pointer()
            .when(editing, |d| {
                d.border_1().border_color(rgb(hue().text_strong))
            })
            .text_field("Search")
            .named("Search call, name, grid")
            .valued(crate::words::raw(self.text("Search")))
            .children(editing.then(|| self.typed_place("Search")))
            .child(icon("zoom", wide(19.0), hue().text_dim))
            .child(match is_empty && !editing {
                true => dim(empty).flex_1().into_any_element(),
                false => self.typed_text("Search", cx),
            })
            .when(!is_empty, |d| {
                d.child(close("clear search").on_click(Self::act(cx, |s| {
                    s.texts.insert("Search", String::new());
                })))
            })
            .on_click(Self::act(cx, |s| {
                s.tablet.writing = false;
                s.edit("Search")
            }))
    }

    /// Shows only the contacts of the callsign in use, or all.
    pub(super) fn own_pill(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (label, on, next) = self.own_filter()?;
        let button = pill("own filter", label, on);
        Some(button.on_click(Self::act(cx, move |s| s.set_option(LOGGED_AS, next))))
    }

    /// The card for a callsign that has no contact yet.
    pub(super) fn first_card(&self, width: f32) -> Option<Div> {
        self.none_as()?;
        let card = self.card_in(&self.card_design(), width, &crate::cards::example());
        let call = self.text("Callsign").trim();
        let words = dim(format!("The card of {call} looks like this."));
        Some(column().gap(px(tight(8.0))).child(card).child(words))
    }

    /// The search and the filter, and one menu for everything else.
    fn log_head(&self, cx: &mut Context<Self>) -> Div {
        let close = self.window.0 < wide(900.0);
        let search = self.log_search(true, cx);
        let sheet = self.tablet.sheet;
        let filters = self.log_filters_on();
        let filter = match filters {
            0 => format!("{} {DOWN}", crate::words::t("Filter")),
            n => format!("{} ({n}) {DOWN}", crate::words::t("Filter")),
        };
        let lit = filters > 0 || sheet == Some(Sheet::Filter);
        let button = pill("filter", filter, lit).when(close, |d| d.px(px(10.0)));
        self.head(Some("Logbook"), cx)
            .child(search)
            .child(self.sheet_button("filter", Sheet::Filter, button, cx))
            .children(self.book_label().map(|label| {
                pill("open logbook", label, true)
                    .on_click(Self::act(cx, |s| s.open_log_tab("Logbooks")))
            }))
            .children(self.own_pill(cx).filter(|_| !close))
            .child(div().flex_1())
            .child(
                pictured("card designs", "edit", "Card designs", false)
                    .on_click(Self::act(cx, |s| s.show(Screen::Cards))),
            )
            .when(!desk() || !self.contacts.is_empty(), |d| {
                d.child(self.look_up_button(cx))
            })
            .child(self.sheet_button(
                "log tools",
                Sheet::LogTools,
                pill(
                    "log tools",
                    raw(format!("{} {DOWN}", crate::words::t("Tools"))),
                    sheet == Some(Sheet::LogTools),
                ),
                cx,
            ))
            .child(self.sheet_button(
                "log more",
                Sheet::LogMore,
                pill(
                    "log more",
                    raw(format!("{} {DOWN}", crate::words::t("More"))),
                    sheet == Some(Sheet::LogMore),
                ),
                cx,
            ))
    }

    /// Why the callbook cannot be asked now, if it cannot.
    pub fn look_up_lacks(&self) -> Option<&'static str> {
        match (self.has_callbook(), self.contacts.is_empty()) {
            (false, _) => Some("Set up a callbook first"),
            (true, true) => Some("No contacts to look up yet"),
            (true, false) => None,
        }
    }

    /// Asks the callbook about the chosen contacts. It is pale while there is nothing to ask.
    fn look_up_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let lacks = self.look_up_lacks();
        let name = match lacks {
            Some(why) => format!("{}, {}", crate::words::t("Look up"), crate::words::t(why)),
            None => crate::words::t("Look up").to_string(),
        };
        pictured("look up contacts", "zoom", "Look up", false)
            .named(raw(name))
            .when(lacks.is_some(), |d| d.opacity(0.45))
            .on_click(Self::act(cx, move |s| match lacks {
                Some(why) => s.say(why),
                None => s.look_up_chosen(),
            }))
    }

    // The table

    pub(crate) fn log_table(&mut self, cx: &mut Context<Self>) -> Div {
        let rows = self.log_rows();
        let none = self.none_as();
        let wrong = self.search_problem();
        let empty = match (self.contacts.len(), rows.len()) {
            // The long sentences are for those who ask for explanations.
            (0, _) if self.config.help => Some(EMPTY),
            (0, _) => Some("No contacts yet"),
            (_, 0) if none.is_some() => none.as_deref(),
            (_, 0) if self.tablet.writing && self.text("Search").trim().is_empty() => {
                Some("No earlier contact with this callsign.")
            }
            (_, 0) if wrong.is_some() => wrong.as_deref(),
            (_, 0) => Some("No contact fits the search and what is chosen above."),
            _ => None,
        };
        let problem = self.records.problem();
        // The widths are for the letters of a computer.
        let letters = small() / 12.0;
        let columns: Rc<Vec<(String, f32)>> = Rc::new(
            self.log_widths(&rows)
                .iter()
                .map(|(name, wide)| (name.clone(), wide * letters))
                .collect(),
        );
        let choosing = self.log.choosing || !self.log.chosen.is_empty();
        let whole: f32 = columns.iter().map(|c| c.1).sum::<f32>()
            + if choosing { tick_width() } else { 0.0 }
            + 2.0 * tight(8.0);
        let list = Rows::of("contacts", rows.len());
        let handle = list.scroll();
        if let Some(place) = self.log.follow.take() {
            handle.scroll_to_item(place, gpui::ScrollStrategy::Nearest);
        }
        let head = self.table_head(&columns, choosing, cx);
        let count = rows.len();
        let lines = uniform_list(
            "contacts",
            count,
            cx.processor(
                move |this: &mut Self, range: std::ops::Range<usize>, _, cx| {
                    list.lines(&rows, range, |place, i| {
                        this.table_line(place, *i, &columns, choosing, cx)
                    })
                },
            ),
        )
        .track_scroll(&handle);
        let table = column()
            .h_full()
            .min_w_full()
            .w(px(whole))
            .flex_none()
            .child(head)
            .child(lines.flex_1().min_h_0());
        card()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .p(px(0.0))
            .gap(px(0.0))
            .children(problem.map(|p| dim(p).px(px(tight(14.0))).py(px(tight(8.0)))))
            .child(match empty {
                Some(_) if desk() && self.contacts.is_empty() => {
                    self.empty_log(cx).into_any_element()
                }
                Some(words) => {
                    let words = column()
                        .flex_1()
                        .p(px(tight(18.0)))
                        .gap(px(tight(12.0)))
                        .child(dim(words.to_string()));
                    let first = self.contacts.is_empty().then(|| self.first_steps(cx));
                    words.children(first).into_any_element()
                }
                None => div()
                    .id("log columns")
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_x_scroll()
                    // The wheel goes through the contacts, not to the side.
                    .restrict_scroll_to_axis()
                    .child(table)
                    .into_any_element(),
            })
            .child(self.log_foot(count, cx))
    }

    fn empty_log(&self, cx: &mut Context<Self>) -> Div {
        let import = pictured("first import", "in", "Import a logbook", false)
            .on_click(Self::act(cx, |s| s.file_wish = Some(FileWish::Import)));
        column()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(px(tight(12.0)))
            .child(icon("log", wide(36.0), hue().text_dim))
            .child(headline("No contacts yet"))
            .child(import)
            .children(self.config.help.then(|| dim(raw("ADIF · ADX · CSV · HRD"))))
    }

    /// What somebody does first in an empty logbook.
    fn first_steps(&self, cx: &mut Context<Self>) -> Div {
        let steps = [
            pictured("first import", "in", "Import a logbook", MAIN)
                .on_click(Self::act(cx, |s| s.file_wish = Some(FileWish::Import))),
            pictured("first contact", "plus", "New contact", false).on_click(Self::act(cx, |s| {
                s.tablet.writing = true;
                s.edit("Call");
            })),
        ];
        let words = "Files of Ham Radio Deluxe, Log4OM, N1MM, WSJT-X, LoTW, eQSL, QRZ and others: ADIF, ADX, CSV, and backups and databases of Ham Radio Deluxe.";
        column()
            .gap(px(tight(12.0)))
            .child(row().gap(px(tight(8.0))).children(steps))
            .children(self.config.help.then(|| dim(words)))
    }

    fn table_head(&self, columns: &[(String, f32)], choosing: bool, cx: &mut Context<Self>) -> Div {
        let order = self.log_order();
        let cells = columns.iter().map(|(column, wide)| {
            let mark = match order {
                Some((name, down)) if name == column => match down {
                    true => " \u{25be}",
                    false => " \u{25b4}",
                },
                _ => "",
            };
            let (name, by) = (column.clone(), column.clone());
            table_cell(*wide, is_number(column))
                .id(SharedString::from(format!("sort {name}")))
                .h_full()
                .items_center()
                .cursor_pointer()
                .hover(|d| d.text_color(rgb(hue().text_strong)))
                .when(!mark.is_empty(), |d| d.text_color(rgb(hue().text_strong)))
                .child(
                    div()
                        .truncate()
                        .child(format!("{}{mark}", crate::words::t(&heading(column)))),
                )
                .named(format!("Sort by {}", crate::words::t(&whole_name(column))))
                .on_click(Self::act(cx, move |s| s.sort_log(&by)))
        });
        let cells: Vec<_> = cells.collect();
        let all =
            !self.log.chosen.is_empty() && self.log_ids().len() == self.contacts_shown().len();
        let tick = choosing.then(|| {
            row()
                .flex_none()
                .w(px(tick_width()))
                .justify_center()
                .child(
                    checkbox("choose all", all)
                        .named("Choose all")
                        .on_click(Self::act(cx, move |s| match all {
                            true => s.choose_no_contacts(),
                            false => s.choose_all_contacts(),
                        })),
                )
        });
        row()
            .flex_none()
            .h(px(sized(40.0, 28.0)))
            .px(px(tight(8.0)))
            .bg(rgb(hue().header))
            .text_size(px(small()))
            .text_color(rgb(hue().text_dim))
            .children(tick)
            .children(cells)
    }

    fn table_line(
        &self,
        place: usize,
        i: usize,
        columns: &[(String, f32)],
        choosing: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let known = self.contacts.get(i);
        let Some((c, entry)) = known.and_then(|c| Some((c, self.entry(&c.id)?))) else {
            return div().h(px(table_height())).into_any_element();
        };
        let (current, chosen) = (i == self.contact, self.is_chosen(&c.id));
        let cells = columns.iter().map(|(column, wide)| {
            let value = self.log_value(column, c, &entry);
            let cell = table_cell(*wide, is_number(column));
            let state = matches!(
                column.as_str(),
                "LOTW" | "EQSL" | "QRZ" | "CLUBLOG" | "CARD"
            );
            match column.as_str() {
                "CALL" => cell
                    .font_weight(BOLD)
                    .text_color(rgb(hue().text_strong))
                    .child(div().truncate().child(value)),
                "COUNTRY" => cell.child(div().truncate().child(value)),
                // A confirmation is what one looks for in these columns.
                _ if state => cell
                    .when(!matches!(value.as_str(), "Confirmed" | "Received"), |d| {
                        d.text_color(rgb(hue().text_dim))
                    })
                    .child(div().truncate().child(value)),
                _ => cell.child(div().truncate().child(raw(&value))),
            }
        });
        let cells: Vec<_> = cells.collect();
        let tick = choosing.then(|| {
            row()
                .flex_none()
                .w(px(tick_width()))
                .justify_center()
                .children(chosen.then(|| icon("check", wide(15.0), hue().text_strong)))
        });
        let id = c.id.clone();
        row()
            .id(("contact", i))
            .w_full()
            .h(px(table_height()))
            .px(px(tight(8.0)))
            .text_size(px(small()))
            .when(place % 2 == 1, |d| d.bg(clear(hue().section, 0x80)))
            .cursor_pointer()
            .when(chosen, |d| d.bg(rgb(hue().button)))
            .when(current, |d| d.bg(rgb(hue().button_lit)))
            .pressed(current || chosen)
            .children(tick)
            .children(cells)
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    if !this.is_chosen(&id) {
                        this.press_contact(i, gpui::Modifiers::default());
                    }
                    this.open_contact_menu(event.position);
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                cx.stop_propagation();
                this.popup = None;
                this.press_contact(i, event.modifiers());
                // On a phone the contact has a page of its own.
                if !this.tablet.on {
                    if !choosing {
                        this.open_contact(i);
                    }
                } else if event.click_count() == 2 && !choosing {
                    this.change_contact();
                    this.tablet.writing = this.changing.is_some();
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// The menu of the right mouse button, which is a sheet where one pressed.
    pub fn open_contact_menu(&mut self, at: gpui::Point<gpui::Pixels>) {
        let place = gpui::Bounds {
            origin: at,
            size: gpui::Size::default(),
        };
        self.places
            .borrow_mut()
            .insert(Place::Opener("contact menu"), place);
        self.tablet.opener = "contact menu";
        self.tablet.sheet = Some(Sheet::LogContact);
    }

    /// How many there are, how many were chosen, and what can be done with those.
    fn log_foot(&self, count: usize, cx: &mut Context<Self>) -> Div {
        let chosen = self.log.chosen.len();
        let words = match (self.contacts.len(), chosen) {
            (0, _) => String::new(),
            (all, _) if all == count => plural(all, "contact"),
            (all, _) => format!("{count} of {}", plural(all, "contact")),
        };
        let stats = (count > 0).then(|| {
            let stats = self.log_stats();
            format!(
                "{}, {}, {} confirmed",
                plural(stats.callsigns, "callsign"),
                match stats.countries.len() {
                    1 => "1 country".to_string(),
                    n => format!("{n} countries"),
                },
                stats.confirmed
            )
        });
        let sending = self.is_completing().then(|| self.completing_words());
        let several = self.log.choosing || chosen > 0;
        let foot = row()
            .flex_none()
            .min_h(px(sized(46.0, 28.0)))
            .px(px(tight(14.0)))
            .gap(px(tight(12.0)))
            .overflow_hidden()
            .whitespace_nowrap()
            .border_t_1()
            .border_color(rgb(hue().line))
            .text_size(px(small()))
            .child(div().child(words));
        if !several {
            return foot
                .children(stats.map(|s| dim(s).min_w_0().truncate()))
                .child(div().flex_1())
                .children(sending.map(dim));
        }
        foot.child(bold(format!("{chosen} chosen")))
            .child(
                chip("all contacts", "All", false)
                    .on_click(Self::act(cx, Self::choose_all_contacts)),
            )
            .child(
                chip("no contacts", "None", false)
                    .on_click(Self::act(cx, Self::choose_no_contacts)),
            )
            .child(div().flex_1())
            .children(sending.map(dim))
            .when(chosen > 0, |d| {
                let button = chip(
                    "contact menu",
                    format!("{} {DOWN}", crate::words::t("With these")),
                    MAIN,
                );
                d.child(self.sheet_button("contact menu", Sheet::LogContact, button, cx))
            })
    }

    // The details of the chosen contact

    fn detail_card(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let below = desk() || self.is_upright();
        let room = self.window.0 - super::RAIL - 2.0 * tight(12.0);
        let (width, height) = match below {
            true => (room - 2.0 * tight(14.0), self.extent(Part::Details)),
            false => (DETAILS - 2.0 * tight(14.0), self.window.1),
        };
        let frame = card()
            .flex_none()
            .min_h_0()
            .p(px(0.0))
            .gap(px(0.0))
            .map(|d| match below {
                true => d.w_full().h(px(height)),
                false => d.w(px(DETAILS)),
            });
        let Some((c, _)) = self.detailed() else {
            let first = self.first_card(360.0);
            return frame
                .p(px(tight(14.0)))
                .child(first.unwrap_or_else(|| dim("The chosen contact is shown here.")))
                .into_any_element();
        };
        let part = self.log.detail.min(MAP);
        let module = match part {
            CARD => Some(Module::Card),
            MAP => Some(Module::ContactMap),
            _ => None,
        };
        let who = joined([raw(&c.name).to_string(), self.how_far(&c)]);
        let head = row()
            .flex_none()
            .min_h(px(sized(52.0, 36.0)))
            .px(px(tight(14.0)))
            .gap(px(tight(8.0)))
            .overflow_hidden()
            .whitespace_nowrap()
            .child(headline(c.call.clone()).flex_none())
            .child(dim(who).min_w_0().truncate());
        let change = chip("change", "Change", false).on_click(Self::act(cx, |s| {
            s.change_contact();
            s.tablet.writing = true;
        }));
        let out = module.and_then(|m| self.out_button(m, cx));
        let parts = self.detail_buttons(&DETAIL_PARTS, cx);
        let parts = row().flex_none().gap(px(tight(4.0))).children(parts);
        // They fit beside the callsign only on a wide screen.
        let head = match below && room > 900.0 {
            true => vec![
                head.child(div().flex_1())
                    .child(parts)
                    .child(change)
                    .children(out)
                    .into_any_element(),
            ],
            false => vec![
                head.child(div().flex_1())
                    .children(out)
                    .child(change)
                    .into_any_element(),
                parts
                    .id("detail parts")
                    .px(px(tight(14.0)))
                    .pb(px(tight(6.0)))
                    .flex_wrap()
                    .into_any_element(),
            ],
        };
        let content = match module {
            Some(module) if self.is_out(module) => self.away(vec![module], cx).into_any_element(),
            Some(Module::Card) => {
                self.detail_picture(&c, width, below.then_some(height - 60.0), cx)
            }
            Some(_) => self.detail_map(cx),
            None => {
                let beside = part == OVERVIEW && below && width > 1000.0;
                let map = beside.then(|| {
                    let map = match self.is_out(Module::ContactMap) {
                        true => self.away(vec![Module::ContactMap], cx).into_any_element(),
                        false => self.detail_map(cx),
                    };
                    div()
                        .flex()
                        .flex_none()
                        .w(px(width * 0.27))
                        .pb(px(tight(10.0)))
                        .pr(px(tight(10.0)))
                        .child(map)
                });
                let width = if beside { width * 0.71 } else { width };
                let lines = self.detail_part(part, width, cx);
                let list = column()
                    .id("contact details")
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .px(px(tight(14.0)))
                    .pb(px(tight(12.0)))
                    .gap(px(tight(8.0)))
                    .text_size(px(small()))
                    .overflow_y_scroll()
                    .children(lines);
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(tight(10.0)))
                    .child(self.scrolls("contact details", list, cx))
                    .children(map)
                    .into_any_element()
            }
        };
        frame.children(head).child(content).into_any_element()
    }

    /// The QSL card with what one does with it.
    fn detail_picture(
        &mut self,
        c: &Contact,
        width: f32,
        height: Option<f32>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let inside = Inside {
            module: Module::Card,
            bare: true,
        };
        // A card is about 1.55 times as wide as high.
        let across = height.map_or(width, |h| (h * 1.55).min(width * 0.6));
        // The card is drawn 12 pixels away from each side.
        let area = (across + 24.0, (across + 24.0) * 2.0);
        let picture = self.within_area(inside, area, |s| s.card_picture(c));
        let picture = div()
            .relative()
            .flex_none()
            .w(px(across))
            .child(picture)
            .child(corners(7.0, hue().panel, None));
        let buttons = [
            chip("save card", "", false)
                .gap(px(tight(8.0)))
                .child(icon("save", wide(18.0), hue().text))
                .child("Save as picture")
                .on_click(Self::act(cx, Self::save_selected_card)),
            chip("print card", "", false)
                .gap(px(tight(8.0)))
                .child(icon("print", wide(18.0), hue().text))
                .child("Print")
                .on_click(cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                    this.print_selected_card(cx);
                    cx.notify();
                })),
        ];
        let (sent, received) = (c.card_sent, c.card == "Received");
        let (id, same) = (c.id.clone(), c.id.clone());
        let state = row()
            .flex_none()
            .gap(px(tight(10.0)))
            .child(self.label("Card sent", "Card actions", cx))
            .child(
                checkbox("sent", sent)
                    .named("Card sent")
                    .on_click(Self::act(cx, move |s| {
                        s.alter(&id, |c, today| c.set_card_sent(!sent, today))
                    })),
            )
            .child(div().pl(px(tight(12.0))).child("Received"))
            .child(
                checkbox("received", received)
                    .named("Card received")
                    .on_click(Self::act(cx, move |s| {
                        s.alter(&same, |c, today| c.set_card_received(!received, today))
                    })),
            );
        let deeds = column()
            .flex_1()
            .min_w_0()
            .gap(px(tight(12.0)))
            .child(self.design_chips(cx))
            .child(row().flex_wrap().gap(px(tight(7.0))).children(buttons))
            .child(state);
        div()
            .id("card")
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(14.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(14.0)))
            .when(height.is_none(), |d| d.flex_col())
            .overflow_y_scroll()
            .child(picture)
            .child(deeds)
            .into_any_element()
    }

    fn detail_map(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let map = self.contact_globe(cx).0;
        column()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(map)
            .child(corners(tight(10.0), hue().panel, None))
            .child(
                chip("open map", "Larger map", false)
                    .absolute()
                    .left(px(8.0))
                    .bottom(px(8.0))
                    .bg(clear(hue().panel, 0xe6))
                    .on_click(Self::act(cx, |s| {
                        s.tablet.contact_map = true;
                        s.editing = None;
                    })),
            )
            .into_any_element()
    }

    /// The fields of a new contact, or of one that is corrected.
    fn write_card(&self, cx: &mut Context<Self>) -> Div {
        let changing = self.changing.is_some();
        let there = self.form_fields();
        let editing = self.editing == Some("Call");
        let head = row()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(
                headline(if changing {
                    "Change contact"
                } else {
                    "New contact"
                })
                .flex_1(),
            )
            .children(self.info("New contact", cx))
            .child(
                chip("cancel", "Cancel", false)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, |s| {
                        s.clear_form();
                        s.editing = None;
                        s.tablet.writing = false;
                    })),
            )
            .child(
                chip("save", "Save", MAIN)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, |s| {
                        s.log_contact();
                        if s.changing.is_none() && s.text("Call").is_empty() {
                            s.editing = None;
                            s.tablet.writing = false;
                        }
                    })),
            );
        let call = column()
            .id("Call")
            .relative()
            .flex_none()
            .justify_center()
            .min_h(px(tight(62.0)))
            .px(px(tight(13.0)))
            .py(px(tight(6.0)))
            .rounded(px(tight(11.0)))
            .border_2()
            .border_color(rgb(if editing {
                hue().text_strong
            } else {
                hue().input_line
            }))
            .bg(rgb(hue().input))
            .cursor_pointer()
            .text_field("Call")
            .named("Callsign")
            .valued(crate::words::raw(self.text("Call")))
            .children(editing.then(|| self.typed_place("Call")))
            .child(
                dim("Callsign")
                    .text_size(px(letters(12.0)))
                    .line_height(px(wide(15.0))),
            )
            .child(
                row()
                    .h(px(tight(34.0)))
                    .font_weight(BOLD)
                    .text_size(px(letters(27.0)))
                    .line_height(px(wide(34.0)))
                    .text_color(rgb(hue().text_strong))
                    .child(self.typed_text("Call", cx)),
            )
            .on_click(Self::act(cx, |s| s.edit("Call")));
        let given = |label: &'static str, value: String| {
            column()
                .id(label)
                .min_h(px(tight(54.0)))
                .justify_center()
                .px(px(tight(13.0)))
                .rounded(px(tight(11.0)))
                .bg(rgb(hue().header))
                .child(
                    dim(label)
                        .text_size(px(letters(12.0)))
                        .line_height(px(wide(15.0))),
                )
                .child(div().truncate().child(value))
        };
        let field = |name: &'static str, empty: &'static str, cx: &mut Context<Self>| {
            self.named_field(name, name, empty, cx)
        };
        // What is not typed comes from the radio and the clock.
        let mut rest = Vec::new();
        if there.contains(&"MHz") {
            rest.push(field("MHz", "145.500", cx));
            rest.push(field("Mode", "FM", cx));
        } else if let Some(rx) = self.receiver() {
            let place = format!("{}, {}", mhz(self.on_air(rx)), rx.mode.label());
            rest.push(given("From the radio", place));
        }
        if there.contains(&"Date") {
            rest.push(field("Date", "Year-month-day", cx));
            rest.push(field("UTC", "16:52", cx));
        } else {
            rest.push(given("Time", format!("Now, {} UTC", &clock()[..5])));
        }
        let known = (!changing).then(|| self.known_line(cx)).flatten();
        let first = row()
            .items_stretch()
            .gap(px(tight(10.0)))
            .child(field("Sent", "", cx).flex_1())
            .child(field("Received", "", cx).flex_1())
            .child(
                field("Name", "", cx)
                    .flex_grow(2.0)
                    .flex_basis(px(wide(10.0))),
            );
        let upright = self.is_upright();
        let narrow = self.window.0 < wide(1250.0);
        let fields = column()
            .id("write contact")
            .pr(px(tight(12.0)))
            .min_h_0()
            .gap(px(tight(10.0)))
            .overflow_y_scroll()
            .child(call)
            // Its place is kept free, so that the fields stay where they are while one types.
            .when(!changing, |d| {
                d.child(
                    row()
                        .flex_none()
                        .h(px(tight(KNOWN)))
                        .overflow_hidden()
                        .children(known),
                )
            })
            .child(first)
            .child(columns(
                2,
                [
                    field("Grid", "Such as JO40", cx),
                    field("Satellite", "None", cx),
                ],
            ))
            .children(
                there
                    .contains(&SENT_MHZ)
                    .then(|| field(SENT_MHZ, "Such as 2400.150", cx)),
            )
            .child(field("Comment", "", cx))
            .children(self.typed_turn_row(cx))
            .child(columns(2, rest))
            .children(self.own_choice(cx))
            .children(self.worked_typed())
            .child(
                self.label("More fields", crate::log_form::MORE_FIELDS, cx)
                    .font_weight(BOLD),
            )
            .children(self.group_parts(
                2,
                |s, label, name, cx| s.named_field(label, name, "", cx),
                cx,
            ));
        // Save stays in sight however far the fields are scrolled.
        card()
            .flex_none()
            .map(|d| match upright {
                true => d.w_full().max_h(px(tight(480.0))),
                false => d.w(px(if narrow { 520.0 } else { 560.0 })),
            })
            .child(head)
            .child(self.scrolls("write contact", fields, cx))
    }

    /// The own callsign of the contact in the fields, if there are several.
    fn own_choice(&self, cx: &mut Context<Self>) -> Option<Div> {
        let all = self.form_callsigns();
        let chips = all.iter().map(|(call, on)| {
            let chosen = call.clone();
            let id = SharedString::from(format!("own {call}"));
            chip(id, call.clone(), *on)
                .on_click(Self::act(cx, move |s| s.choose_form_callsign(&chosen)))
        });
        let chips: Vec<_> = chips.collect();
        let label = self
            .label(OF_ME, OF_CONTACT, cx)
            .text_size(px(small()))
            .text_color(rgb(hue().text_dim));
        (!all.is_empty()).then(|| {
            column()
                .flex_none()
                .gap(px(tight(6.0)))
                .child(label)
                .child(wrap(chips))
        })
    }

    /// All contacts on a map that fills the screen.
    fn whole_map(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (map, (who, about)) = self.contact_globe(cx);
        let mut choose = |id: &'static str, key: &'static str| {
            let chosen = Some(self.option(key));
            let all = Self::entries(key).into_iter().map(|o| (o, o));
            Self::segments(id, all, chosen, cx, move |s, o| s.set_option(key, o)).occlude()
        };
        let filters = [choose("bands", "Band"), choose("modes", "Contact mode")];
        let narrow = self.window.0 < wide(1250.0);
        column()
            .relative()
            .flex_1()
            .min_h_0()
            .child(map)
            .child(
                row()
                    .absolute()
                    .left(px(tight(14.0)))
                    .top(px(tight(12.0)))
                    .gap(px(tight(8.0)))
                    .items_start()
                    .child(
                        pill("back to the log", "\u{2039} Logbook", false)
                            .occlude()
                            .on_click(Self::act(cx, |s| s.tablet.contact_map = false)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(tight(8.0)))
                            .when(narrow, |d| d.flex_col().items_start())
                            .children(filters),
                    ),
            )
            .child({
                let around = self.option(FACE) == FACES[1];
                let view = pill("map view", FACES[1], around)
                    .pressed(around)
                    .on_click(Self::act(cx, Self::turn_map));
                let switches = SWITCHES.map(|name| {
                    let on = self.is_on(name);
                    pill(name, name, on)
                        .pressed(on)
                        .on_click(Self::act(cx, move |s| s.toggle(name)))
                });
                column()
                    .absolute()
                    .occlude()
                    .right(px(tight(14.0)))
                    .bottom(px(tight(74.0)))
                    .items_end()
                    .gap(px(tight(8.0)))
                    .child(view)
                    .children(switches)
            })
            .child(
                round("center", "center", false)
                    .absolute()
                    .right(px(tight(14.0)))
                    .bottom(px(tight(14.0)))
                    .occlude()
                    .on_click(Self::act(cx, Self::center_globe)),
            )
            .child(
                row()
                    .absolute()
                    .occlude()
                    .left(px(tight(14.0)))
                    .bottom(px(tight(14.0)))
                    .w(px(wide(440.0)))
                    .p(px(tight(14.0)))
                    .gap(px(tight(10.0)))
                    .rounded(px(tight(14.0)))
                    .bg(clear(hue().panel, 0xf0))
                    .child(two_lines(who, about))
                    .child(
                        chip("open", "Open", false)
                            .h(px(tight(44.0)))
                            .on_click(Self::act(cx, |s| s.tablet.contact_map = false)),
                    ),
            )
            .into_any_element()
    }

    /// A line of a sheet that does something and closes it.
    pub(super) fn log_deed(
        &self,
        picture: &'static str,
        name: impl Into<SharedString>,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let name = name.into();
        line()
            .id(SharedString::from(format!("deed {name}")))
            .min_h(px(sized(46.0, 32.0)))
            .py(px(0.0))
            .cursor_pointer()
            .child(icon(picture, wide(18.0), hue().text))
            .child(div().min_w_0().truncate().child(name))
            .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                cx.stop_propagation();
                this.tablet.sheet = None;
                this.editing = None;
                run(this, cx);
                cx.notify();
            }))
    }

    /// The pages of the logbook, under More.
    pub(super) fn log_sheet(&self, cx: &mut Context<Self>) -> Div {
        use crate::log_parts::Part;
        let pages = Part::MORE.map(|part| {
            self.log_deed(part.picture(), part.short(), cx, move |s, _| {
                s.choose_log_part(part)
            })
        });
        column().children(pages)
    }

    /// What one does with the contacts, under Tools.
    pub(super) fn log_tools_sheet(&self, cx: &mut Context<Self>) -> Div {
        let export = match self.only_logged_as() {
            Some(call) => format!("Export ADIF file of {call}"),
            None => "Export ADIF file".into(),
        };
        let sync = format!("Sync now, {}", self.sync_short().0);
        let count = format!(
            "{} of {} contacts are shown",
            self.contacts_shown().len(),
            self.contacts.len()
        );
        let choosing = self.log.choosing || !self.log.chosen.is_empty();
        let tick = |on: bool, picture: &'static str| if on { "check" } else { picture };
        let details = self.is_on(crate::log_table::DETAILS);
        let spots = self.is_on(crate::cluster::list::BELOW_LOG);
        let mut contacts = vec![
            self.log_deed(
                "plus",
                if desk() {
                    "New blank contact"
                } else {
                    "New contact"
                },
                cx,
                |s, _| {
                    s.clear_form();
                    s.tablet.writing = true;
                    s.edit("Call");
                },
            ),
            self.log_deed("edit", "Change", cx, |s, _| {
                s.change_contact();
                s.tablet.writing = s.changing.is_some();
            }),
            self.log_deed("trash", "Delete", cx, |s, _| s.ask_delete_chosen()),
        ];
        if self.log.can_undo().is_some() {
            contacts.push(self.log_deed("back", "Undo", cx, |s, _| {
                let result = s.undo_many();
                s.tell(result);
            }));
        }
        contacts.extend([
            // The tick is there only while several are being chosen.
            self.log_deed(tick(choosing, "grid"), "Choose several", cx, |s, _| {
                s.toggle_choosing()
            }),
            self.log_deed("copy", "Change several", cx, |s, _| {
                s.open_log_tab("Change several")
            }),
            self.log_deed("copy", "Paste contacts", cx, |s, cx| s.paste_contacts(cx)),
            self.log_deed("own", "Selected contact in Google Earth", cx, |s, _| {
                s.show_in_map_program()
            }),
        ]);
        let call = self.contacts.get(self.contact).map(|c| c.call.clone());
        contacts.extend(call.map(|c| {
            let words = format!("Add {c} as a station for satellites");
            self.log_deed("sat", words, cx, |s, _| s.add_station_of_contact())
        }));
        let list = vec![
            self.log_deed("log", "View", cx, |s, _| {
                s.tablet.sheet = Some(Sheet::LogView)
            }),
            self.log_deed("stack", "Columns", cx, |s, _| {
                s.tablet.sheet = Some(Sheet::LogLayout)
            }),
            self.log_deed(tick(details, "side"), "Details", cx, |s, _| {
                s.toggle(crate::log_table::DETAILS)
            }),
            self.log_deed("map", "Map of the contacts", cx, |s, _| {
                s.tablet.contact_map = true
            }),
            self.log_deed(tick(spots, "tag"), "DX spots below", cx, |s, _| {
                s.toggle(crate::cluster::list::BELOW_LOG)
            }),
        ];
        let mut send = Vec::new();
        // What needs an account is only there once one is set up.
        if self.has_online_log() {
            send.extend([
                self.log_deed("cloud", "Send online", cx, |s, _| s.send_chosen()),
                self.log_deed("down", "Fetch confirmations", cx, |s, _| {
                    s.fetch_everywhere()
                }),
            ]);
        }
        send.extend([
            self.log_deed("qsl", "Cards and labels", cx, |s, _| {
                s.open_log_tab("Cards and labels")
            }),
            self.log_deed("cloud", sync, cx, |s, _| s.press_sync()),
        ]);
        let book = vec![
            self.log_deed("in", "Import a logbook", cx, |s, _| {
                s.file_wish = Some(FileWish::Import)
            }),
            self.log_deed("out", export, cx, |s, _| {
                s.file_wish = Some(FileWish::Export)
            }),
            self.log_deed("out", "Export for Google Earth (KML)", cx, |s, _| {
                s.save_files(crate::log_tools::Form::Kml)
            }),
            self.log_deed("data", "Back up the logbook", cx, |s, _| s.save_backup()),
            self.log_deed("dsp", "New contacts", cx, |s, _| {
                s.open_log_tab("New contacts")
            }),
            self.log_deed("log", "Several logbooks", cx, |s, _| {
                s.open_log_tab("Logbooks")
            }),
            self.log_deed("net", "Contacts from other programs", cx, |s, _| {
                s.open_log_tab("Other programs")
            }),
        ];
        // Each group under its name. A computer has room for two groups beside each other.
        let group = |name: &'static str, deeds: Vec<Stateful<Div>>| {
            let name = dim(name).text_size(px(small())).pt(px(tight(6.0)));
            column().flex_1().min_w_0().child(name).children(deeds)
        };
        let (contacts, list) = (group("Contacts", contacts), group("List", list));
        let (send, book) = (group("Send and print", send), group("Logbook", book));
        let groups = match desk() {
            true => row()
                .items_start()
                .gap(px(18.0))
                .child(column().flex_1().min_w_0().child(contacts).child(send))
                .child(column().flex_1().min_w_0().child(list).child(book)),
            false => column().child(contacts).child(list).child(send).child(book),
        };
        column()
            .child(groups)
            .child(dim(count).text_size(px(small())))
    }

    /// The views as a list. The own ones and the years are among them.
    pub(super) fn log_view_sheet(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.log_view().map(|v| v.name);
        let views = self.log_views().into_iter().map(|view| {
            let on = match &chosen {
                Some(name) => *name == view.name,
                None => view.name == crate::log_table::EVERY,
            };
            let name = view.name.clone();
            let picture = if on { "check" } else { "" };
            self.log_deed(picture, view.name, cx, move |s, _| s.choose_log_view(&name))
        });
        let views: Vec<_> = views.collect();
        column()
            .child(self.sheet_head("What the list shows", cx))
            .child(column().children(views))
            .child(self.log_deed("edit", "Filter and own views", cx, |s, _| {
                s.open_log_tab("Views and filter")
            }))
    }

    pub(super) fn log_layout_sheet(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.log_layout().name;
        let layouts = self.log_layouts().into_iter().map(|layout| {
            let picture = if layout.name == chosen { "check" } else { "" };
            let name = layout.name.clone();
            self.log_deed(picture, layout.name, cx, move |s, _| {
                s.choose_log_layout(&name)
            })
        });
        let layouts: Vec<_> = layouts.collect();
        column()
            .child(self.sheet_head("Columns", cx))
            .child(column().children(layouts))
            .child(self.log_deed("edit", "Choose columns", cx, |s, _| {
                s.open_log_tab("Columns")
            }))
    }

    /// What can be done with the chosen contacts, or with the one that was pressed.
    pub(super) fn contact_sheet(&self, cx: &mut Context<Self>) -> Div {
        let ids = self.chosen_contacts();
        let one = self.contacts.get(self.contact).filter(|_| ids.len() == 1);
        let head = match one {
            Some(c) => c.call.clone(),
            None => plural(ids.len(), "contact"),
        };
        let mut deeds = Vec::new();
        if let Some(c) = one {
            let (call, page) = (c.call.clone(), c.call.clone());
            let who = c.call.clone();
            let ask = format!("Who is {who}");
            deeds.extend([
                self.log_deed("edit", "Change", cx, |s, _| {
                    s.change_contact();
                    s.tablet.writing = s.changing.is_some();
                }),
                self.log_deed(
                    "log",
                    format!("All contacts with {call}"),
                    cx,
                    move |s, _| {
                        s.texts.insert("Search", format!("call=={call}"));
                    },
                ),
                self.log_deed("zoom", ask, cx, move |s, _| {
                    s.look_up_here(&who);
                }),
                self.log_deed("own", "Open the page at QRZ.com", cx, move |s, _| {
                    s.open_qrz_page(&page);
                }),
            ]);
        }
        deeds.extend([
            self.log_deed("zoom", "Look up", cx, |s, _| s.look_up_chosen()),
            self.log_deed("map", "Fill in country and zones", cx, |s, _| {
                let result = s.fill_places(&s.chosen_contacts(), false);
                s.tell(result);
            }),
            self.log_deed("ruler", "Fill in distance and direction", cx, |s, _| {
                let result = s.fill_ways(&s.chosen_contacts());
                s.tell(result);
            }),
            self.log_deed("copy", "Copy", cx, |s, cx| s.copy_contacts(cx)),
            self.log_deed("out", "Save as a file", cx, |s, _| {
                s.log.chosen.extend(s.chosen_contacts());
                s.open_log_tab("Files");
            }),
            self.log_deed("qsl", "Print or save QSL cards", cx, |s, _| {
                s.log.chosen.extend(s.chosen_contacts());
                s.open_log_tab("Cards and labels");
            }),
            self.log_deed("dsp", "Change a field", cx, |s, _| {
                s.log.chosen.extend(s.chosen_contacts());
                s.open_log_tab("Change several");
            }),
            self.log_deed("trash", "Delete", cx, |s, _| s.ask_delete_chosen())
                .text_color(rgb(hue().transmit_text)),
        ]);
        column()
            .child(headline(head))
            .child(column().children(deeds))
            .child(self.mark_part(cx))
    }

    /// The buttons that note what was sent and received, for the chosen contacts.
    pub fn mark_part(&self, cx: &mut Context<Self>) -> Div {
        let lines =
            [(false, "Mark as sent"), (true, "Mark as received")].map(|(received, name)| {
                let places = [None].into_iter().chain(Online::ALL.map(Some));
                let places =
                    places.filter(|p| !received || p.is_none_or(|p| p.received().is_some()));
                let some = places.map(|place| {
                    let label = place.map_or("Card", Online::label);
                    let id = SharedString::from(format!("{name} {label}"));
                    chip(id, label, false).on_click(Self::act(cx, move |s| {
                        let ids = s.chosen_contacts();
                        let result = s.mark_contacts(&ids, place, received, true);
                        s.tell(result);
                        s.tablet.sheet = None;
                    }))
                });
                let some: Vec<_> = some.collect();
                column()
                    .gap(px(tight(6.0)))
                    .child(dim(name).text_size(px(small())))
                    .child(wrap(some))
            });
        column().gap(px(tight(10.0))).children(lines)
    }
}

/// A cell of the table. All cells of a column have the same width.
fn table_cell(wide: f32, number: bool) -> Div {
    div()
        .flex()
        .flex_grow(wide)
        .flex_shrink(0.0)
        .flex_basis(px(wide))
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .pr(px(10.0))
        .when(number, |d| d.justify_end())
}
