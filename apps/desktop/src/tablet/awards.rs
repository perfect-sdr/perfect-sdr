// SPDX-License-Identifier: MPL-2.0

//! The awards with what the logbook has of them, and who is behind a callsign.

use gpui::{AnyElement, Context, Div, Stateful, div, px, relative, rgb, uniform_list};
use perfect_sdr_entity::{Award, List, Score, Status, Tally};

use super::*;
use crate::awards::{AWARD, BAND, Line, MODE, SHOWN, score_words};
use crate::lookup::{FIND, PAGE};
use crate::phone::log::joined;
use crate::reader::Rows;
use crate::words::prelude::*;
use crate::words::raw;

/// Room for a band in the table of an award.
const CELL: f32 = 46.0;

fn line_height() -> f32 {
    sized(46.0, 34.0)
}

/// How far something is, with what is confirmed.
fn progress(part: f32) -> Div {
    div()
        .flex_none()
        .w_full()
        .h(px(4.0))
        .rounded(px(2.0))
        .bg(rgb(hue().button))
        .child(
            div()
                .h_full()
                .w(relative(part.clamp(0.0, 1.0)))
                .rounded(px(2.0))
                .bg(rgb(hue().selected)),
        )
}

/// Full if it is confirmed, a frame if it was only worked.
fn mark(status: Status) -> Div {
    let size = px(sized(16.0, 12.0));
    let mark = div().size(size).rounded(px(3.0)).border_1();
    match status {
        Status::New => div().size(size),
        Status::Worked => mark.border_color(rgb(hue().selected)),
        Status::Confirmed => mark
            .border_color(rgb(hue().selected))
            .bg(rgb(hue().selected)),
    }
}

impl Station {
    pub(super) fn awards_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let upright = self.is_upright();
        let filter = |key: &'static str, name: &str| {
            let chosen = self.option(key);
            let label = match chosen {
                "All" => format!("{name} {DOWN}"),
                chosen => format!("{chosen} {DOWN}"),
            };
            pill(key, label, chosen != "All")
        };
        let (band, mode) = (filter(BAND, "All bands"), filter(MODE, "All modes"));
        let head = self
            .head(Some("Awards"), cx)
            .child(self.list_button(BAND, band, cx))
            .child(self.list_button(MODE, mode, cx))
            .children(self.own_pill(cx))
            .child(div().flex_1())
            .child(self.look_up_field(cx));
        let list = self.awards_list(cx);
        let beside = match self.lookup.shown.clone() {
            Some(call) => self.person_card(&call, cx),
            None => self.award_card(cx),
        };
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)));
        let body = match upright {
            true => body
                .flex_col()
                .child(list.flex_none().h(relative(0.34)))
                .child(beside.flex_1()),
            false => body
                .child(list.flex_none().w(px(wide(330.0))))
                .child(beside.flex_1().min_w_0()),
        };
        vec![head.into_any_element(), body.into_any_element()]
    }

    fn look_up_field(&self, cx: &mut Context<Self>) -> Div {
        let editing = self.editing == Some(FIND);
        let typed = self.text(FIND).to_string();
        let caret = editing && (self.ticks / 22).is_multiple_of(2);
        let blank = typed.is_empty() && !editing;
        let field = row()
            .id(FIND)
            .relative()
            .w(px(wide(230.0)))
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
            .text_field(FIND)
            .named("Look up a callsign")
            .valued(crate::words::raw(self.text(FIND)))
            .children(editing.then(|| self.typed_place(FIND)))
            .child(icon("zoom", wide(19.0), hue().text_dim))
            .child(match blank {
                true => dim("Look up a callsign"),
                false => div().child(typed),
            })
            .child(
                div()
                    .flex_none()
                    .w(px(2.0))
                    .h(px(tight(19.0)))
                    .ml(px(tight(-6.0)))
                    .when(caret, |d| d.bg(rgb(hue().text_strong))),
            )
            .on_click(Self::act(cx, |s| s.edit(FIND)));
        row()
            .flex_none()
            .gap(px(tight(6.0)))
            .children(self.info(FIND, cx))
            .child(field)
    }

    fn awards_list(&self, cx: &mut Context<Self>) -> Div {
        let all = self.awards();
        let filter = self.award_filter();
        let open = self.open_award().map(|a| a.id);
        let open = open.filter(|_| self.lookup.shown.is_none());
        let lines = all.0.iter().map(|award| {
            let tally = self.tally(award, filter);
            let id = award.id.clone();
            let on = open.as_ref() == Some(&id);
            column()
                .id(gpui::SharedString::from(format!("award {id}")))
                .flex_none()
                .px(px(tight(10.0)))
                .py(px(tight(8.0)))
                .gap(px(tight(6.0)))
                .rounded(px(tight(10.0)))
                .cursor_pointer()
                .when(on, |d| d.bg(rgb(hue().button)))
                .child(
                    row()
                        .gap(px(tight(8.0)))
                        .child(bold(award.short.clone()).flex_none())
                        .child(
                            dim(award.name.clone())
                                .flex_1()
                                .truncate()
                                .text_size(px(small())),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(small()))
                                .child(self.award_words(award, &tally)),
                        ),
                )
                .child(progress(self.award_part(award, &tally)))
                .on_click(Self::act(cx, move |s| {
                    s.texts.insert(AWARD, id.clone());
                    s.close_lookup();
                }))
                .into_any_element()
        });
        let lines: Vec<_> = lines.collect();
        let list = column()
            .id("awards")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(lines);
        card()
            .min_h_0()
            .p(px(tight(8.0)))
            .child(self.scrolls("awards", list, cx))
    }

    fn award_card(&self, cx: &mut Context<Self>) -> Div {
        let Some(award) = self.open_award() else {
            return card().child(dim("Choose an award."));
        };
        let tally = self.tally(&award, self.award_filter());
        let rules = award.link.clone();
        let title = row()
            .flex_none()
            .gap(px(tight(10.0)))
            .child(headline(award.name.clone()).flex_none())
            .children(tally.is_done(&award).then(|| dim("Reached").flex_none()))
            .child(div().flex_1())
            .children(award.list.map(|list| self.names_button(list, cx)))
            .children((!rules.is_empty()).then(|| {
                chip("rules", "Rules", false).on_click(Self::act(cx, move |s| {
                    s.shared.open = Some(rules.clone());
                }))
            }))
            .children(self.info("Award", cx));
        let lines = self.award_lines(&award, &tally, self.option(SHOWN));
        card()
            .min_h_0()
            .child(title)
            .child(dim(award.about.clone()).flex_none())
            .child(self.scores(&award, &tally))
            .child(row().flex_none().child(self.option_segments(SHOWN, cx)))
            .child(self.award_table(&tally, lines, cx))
    }

    /// Loads the names of parks and the like, which the app may not bring along.
    fn names_button(&self, list: List, cx: &mut Context<Self>) -> Stateful<Div> {
        let label = match (self.is_loading_names(), self.names_of(list)) {
            (Some(l), _) if l == list => "Loading names".into(),
            (_, None) => format!("Load names of {}", list.label()),
            _ => "Renew names".to_string(),
        };
        chip("names", label, false).on_click(Self::act(cx, move |s| {
            if let Err(e) = s.load_names(list) {
                s.say(e);
            }
        }))
    }

    fn scores(&self, award: &Award, tally: &Tally) -> Div {
        let several = tally.scores.len() > 1;
        let score = |s: &Score| {
            let title = match s.band {
                "" => String::new(),
                band => format!("{band}  "),
            };
            let words = match award.confirm.is_empty() {
                true => String::new(),
                false => format!("{} worked", s.worked),
            };
            column()
                .flex_none()
                .w(px(wide(if several { 136.0 } else { 300.0 })))
                .p(px(tight(9.0)))
                .gap(px(tight(5.0)))
                .rounded(px(tight(10.0)))
                .bg(rgb(hue().section))
                .child(bold(format!("{title}{}", score_words(s))))
                .children(s.need.map(|_| progress(s.part())))
                .children((!words.is_empty()).then(|| dim(words).text_size(px(small()))))
        };
        row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(7.0)))
            .children(tally.scores.iter().map(score))
    }

    fn award_table(&self, tally: &Tally, lines: Vec<Line>, cx: &mut Context<Self>) -> Div {
        let list = if self.is_upright() { 0.0 } else { wide(340.0) };
        let room = self.window.0 - RAIL - list - tight(60.0);
        // The names need a part of it too.
        let fits = ((room - wide(300.0)) / wide(CELL)).max(1.0) as usize;
        let bands: Vec<&'static str> = tally.bands.iter().copied().take(fits).collect();
        let more = tally.bands.len() - bands.len();
        let empty = lines.is_empty().then(|| {
            dim(match self.contacts.is_empty() {
                true => "Nothing yet. Contacts in your logbook count by themselves.",
                false => "Nothing here.",
            })
            .p(px(tight(6.0)))
        });
        let head = bands.iter().map(|b| {
            row()
                .flex_none()
                .w(px(wide(CELL)))
                .justify_center()
                .child(match *b {
                    "Satellite" => "Sat",
                    b => b,
                })
        });
        let head = dim("")
            .flex()
            .flex_none()
            .pr(px(tight(10.0)))
            .text_size(px(small()))
            .child(
                div()
                    .flex_1()
                    .children((more > 0).then(|| format!("{more} more bands: choose one above"))),
            )
            .children(head);
        let count = lines.len();
        let list = Rows::of("award lines", count);
        let handle = list.scroll();
        let rows = uniform_list(
            "award lines",
            count,
            cx.processor(move |_: &mut Self, range: std::ops::Range<usize>, _, cx| {
                list.lines(&lines, range, |i, line| {
                    Self::award_line(i, line, &bands, cx)
                })
            }),
        )
        .track_scroll(&handle);
        column()
            .flex_1()
            .min_h_0()
            .gap(px(tight(4.0)))
            .children(empty)
            .child(head)
            .child(rows.flex_1().min_h_0())
    }

    fn award_line(index: usize, line: &Line, bands: &[&str], cx: &mut Context<Self>) -> AnyElement {
        let color = match line.status {
            Status::New => hue().text_dim,
            _ => hue().text,
        };
        // Numbers of countries say nothing to anybody.
        let number = line.key.bytes().all(|b| b.is_ascii_digit());
        let words = match (line.name.is_empty(), number) {
            (true, _) => line.key.clone(),
            (_, true) => line.name.clone(),
            _ => format!("{}  {}", line.key, line.name),
        };
        let best = line.cells.iter().flatten().max_by_key(|c| c.0);
        let best = best.map(|c| c.1.clone());
        let cells = line
            .cells
            .iter()
            .zip(bands)
            .enumerate()
            .map(|(i, (cell, band))| {
                let cell = cell.clone();
                row()
                    .id(("band", i))
                    .flex_none()
                    .w(px(wide(CELL)))
                    .h_full()
                    .justify_center()
                    .children(cell.as_ref().map(|c| mark(c.0)))
                    .when_some(cell, |d, (status, contact)| {
                        d.cursor_pointer()
                            .named(match status {
                                Status::Confirmed => format!("{band}, Confirmed"),
                                _ => format!("{band}, Worked"),
                            })
                            .on_click(Self::act(cx, move |s| s.show_award_contact(&contact)))
                    })
            });
        row()
            .id(("award line", index))
            .w_full()
            .h(px(line_height()))
            .pr(px(tight(10.0)))
            .border_b_1()
            .border_color(rgb(hue().line))
            .text_color(rgb(color))
            .child(div().flex_1().min_w_0().truncate().child(words))
            .children(cells)
            .when_some(best, |d, contact| {
                d.cursor_pointer()
                    .on_click(Self::act(cx, move |s| s.show_award_contact(&contact)))
            })
            .into_any_element()
    }

    /// Everything about a callsign.
    fn person_card(&self, call: &str, cx: &mut Context<Self>) -> Div {
        let facts = self.facts_of(call);
        let person = facts.person.as_deref();
        let who = person.map_or(String::new(), |p| {
            joined([raw(&p.name).to_string(), raw(&p.city).to_string()])
        });
        let title = row()
            .flex_none()
            .gap(px(tight(10.0)))
            .child(headline(facts.call.clone()).flex_none())
            .child(div().flex_1().truncate().child(who))
            .child(
                chip("log looked up", "Log contact", false)
                    .on_click(Self::act(cx, Self::log_looked_up)),
            )
            .children(person.filter(|p| !p.page.is_empty()).map(|_| {
                chip("page of person", "Open page", false)
                    .on_click(Self::act(cx, Self::open_person))
            }))
            .child(
                chip("close person", "Close", false).on_click(Self::act(cx, Self::close_lookup)),
            );
        let worth = self.worth_words(&facts.standing);
        let facts_shown = self.fact_words(&facts).into_iter().map(|(name, text)| {
            row()
                .flex_none()
                .w(px(wide(300.0)))
                .min_h(px(tight(32.0)))
                .gap(px(tight(8.0)))
                .child(dim(name).flex_none().w(px(wide(116.0))))
                .child(div().flex_1().min_w_0().truncate().child(text))
        });
        let source = match person {
            Some(_) => format!("Data provided by {}", self.option(crate::lookup::WAY)),
            None => facts.words.clone(),
        };
        let settings = (person.is_none() && !facts.words.is_empty()).then(|| {
            chip("callbook settings", "Callbook settings", false)
                .on_click(Self::act(cx, |s| s.open_settings(PAGE)))
        });
        let earlier: Vec<AnyElement> = facts
            .earlier
            .iter()
            .filter_map(|id| self.contact_by_id(id))
            .map(|c| {
                let id = c.id.clone();
                let about = joined([c.date.clone(), c.band.clone(), c.mode.clone()]);
                line()
                    .id(gpui::SharedString::from(format!("earlier {id}")))
                    .cursor_pointer()
                    .child(div().flex_1().child(about))
                    .child(dim(c.card).flex_none())
                    .on_click(Self::act(cx, move |s| s.show_award_contact(&id)))
                    .into_any_element()
            })
            .collect();
        let count = match earlier.len() {
            0 => "No contact yet".into(),
            1 => "1 contact".to_string(),
            n => format!("{n} contacts"),
        };
        let content = column()
            .id("person")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(tight(10.0)))
            .children((!worth.is_empty()).then(|| bold(worth).flex_none()))
            .child(
                row()
                    .flex_none()
                    .flex_wrap()
                    .gap_x(px(tight(24.0)))
                    .children(facts_shown),
            )
            .child(
                row()
                    .flex_none()
                    .gap(px(tight(10.0)))
                    .child(dim(source).text_size(px(small())))
                    .children(settings),
            )
            .child(above(count))
            .children(earlier);
        card()
            .min_h_0()
            .child(title)
            .child(self.scrolls("person", content, cx))
    }
}
