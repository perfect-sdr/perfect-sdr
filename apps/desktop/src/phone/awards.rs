// SPDX-License-Identifier: MPL-2.0

//! The awards and the lookup of a callsign on a phone.

use gpui::{AnyElement, Context, div, px, rgb, uniform_list};
use perfect_sdr_entity::Status;

use super::Page;
use super::kit::*;
use super::log::joined;
use crate::awards::{AWARD, BAND, Line, MODE, SHOWN, score_words};
use crate::lookup::{FIND, PAGE};
use crate::reader::Rows;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

/// Height of a line of an award.
const LINE: f32 = 56.0;

impl Station {
    pub fn award_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let options = chip(
            "award options",
            "Filter",
            self.award_filter() != Default::default(),
        )
        .on_click(Self::act(cx, |s| s.open_page(Page::AwardOptions)));
        let title = self.small_title("Awards", Some(options), cx);
        let filter = self.award_filter();
        let mut content = vec![
            self.typing_line("Look up", FIND, "Callsign", cx)
                .into_any_element(),
        ];
        for award in &self.awards().0 {
            let tally = self.tally(award, filter);
            let id = award.id.clone();
            content.push(
                entry(gpui::SharedString::from(format!("award {id}")))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .py(px(9.0))
                            .gap(px(5.0))
                            .child(
                                row()
                                    .gap(px(8.0))
                                    .child(bold(award.short.clone()).flex_1())
                                    .child(self.award_words(award, &tally)),
                            )
                            .child(dim(award.name.clone()).truncate().text_size(px(14.0)))
                            .child(bar(self.award_part(award, &tally), hue().selected)),
                    )
                    .child(more(""))
                    .on_click(Self::act(cx, move |s| {
                        s.texts.insert(AWARD, id.clone());
                        s.open_page(Page::Award);
                    }))
                    .into_any_element(),
            );
        }
        self.rolls("award list", title, content, cx)
    }

    pub fn award_options(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Filter", None, cx);
        let content = [
            self.option_line("Band", BAND, cx),
            self.option_line("Mode", MODE, cx),
        ];
        self.rolls("award options", title, content, cx)
    }

    pub fn award_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(award) = self.open_award() else {
            return self.award_list(cx);
        };
        let rules = award.link.clone();
        let button = chip("rules", "Rules", false)
            .on_click(Self::act(cx, move |s| s.shared.open = Some(rules.clone())));
        let title = self.small_title(award.short.clone(), Some(button), cx);
        let tally = self.tally(&award, self.award_filter());
        let scores = tally.scores.iter().map(|s| {
            column()
                .id(gpui::SharedString::from(format!("score {}", s.band)))
                .flex_none()
                .w(px(150.0))
                .gap(px(6.0))
                .child(format!("{} {}", s.band, score_words(s)))
                .child(bar(s.part(), hue().selected))
        });
        let scores = strip("scores", scores.collect::<Vec<_>>());
        let chosen = self.option(SHOWN);
        let shown = Self::entries(SHOWN).into_iter().map(|o| {
            chip(o, o, o == chosen).on_click(Self::act(cx, move |s| s.set_option(SHOWN, o)))
        });
        let shown: Vec<_> = shown.collect();
        let names = award.list.map(|list| {
            let label = match (self.is_loading_names(), self.names_of(list)) {
                (Some(_), _) => "Loading names",
                (_, None) => "Load names",
                _ => "Renew names",
            };
            chip("names", label, false).on_click(Self::act(cx, move |s| {
                if let Err(e) = s.load_names(list) {
                    s.say(e);
                }
            }))
        });
        let shown = strip(
            "award shown",
            shown.into_iter().chain(names).collect::<Vec<_>>(),
        );
        let lines = self.award_lines(&award, &tally, chosen);
        let bands = tally.bands.clone();
        let empty = lines.is_empty().then(|| remark("Nothing here."));
        let list = Rows::of("award lines", lines.len());
        let handle = list.scroll();
        let rows = uniform_list(
            "award lines",
            lines.len(),
            cx.processor(move |_: &mut Self, range: std::ops::Range<usize>, _, cx| {
                list.lines(&lines, range, |i, line| {
                    Self::award_entry(i, line, &bands, cx)
                })
            }),
        )
        .track_scroll(&handle);
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(remark(award.about.clone()))
            .child(scores)
            .child(shown)
            .children(empty)
            .child(rows.flex_1().min_h_0())
            .into_any_element()
    }

    fn award_entry(
        index: usize,
        line: &Line,
        bands: &[&'static str],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let number = line.key.bytes().all(|b| b.is_ascii_digit());
        let name = match (line.name.is_empty(), number) {
            (true, _) => line.key.clone(),
            (_, true) => line.name.clone(),
            _ => format!("{} {}", line.key, line.name),
        };
        let cells = bands.iter().zip(&line.cells);
        let worked: Vec<&str> = cells.filter_map(|(b, c)| c.as_ref().map(|_| *b)).collect();
        let best = line.cells.iter().flatten().max_by_key(|c| c.0);
        let best = best.map(|c| c.1.clone());
        entry(("award line", index))
            .h(px(LINE))
            .child(two_lines(name, worked.join(", ")))
            .child(
                div()
                    .flex_none()
                    .text_color(rgb(match line.status {
                        Status::New => hue().text_dim,
                        _ => hue().text_soft,
                    }))
                    .child(match line.status {
                        Status::New => "Missing",
                        status => status.label(),
                    }),
            )
            .when_some(best, |d, contact| {
                d.on_click(Self::act(cx, move |s| s.open_logged(&contact)))
            })
            .into_any_element()
    }

    /// Opens the page of a contact.
    pub(super) fn open_logged(&mut self, id: &str) {
        if let Some(index) = self.contacts.iter().position(|c| c.id == id) {
            self.open_contact(index);
        }
    }

    /// Opens the page about the callsign that was looked up.
    pub fn show_person(&mut self) {
        self.open_page(Page::Person);
    }

    pub fn person_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let call = self.lookup.shown.clone().unwrap_or_default();
        let facts = self.facts_of(&call);
        let title = self.small_title(call, None, cx);
        let mut content = Vec::new();
        if let Some(p) = facts.person.as_deref() {
            let who = two_lines(raw(&p.name), raw(&p.city));
            content.push(entry("person").child(who).into_any_element());
        }
        let worth = self.worth_words(&facts.standing);
        if !worth.is_empty() {
            content.push(remark(worth).into_any_element());
        }
        for (name, text) in self.fact_words(&facts) {
            content.push(self.fact_line(name, name, text, cx));
        }
        if facts.person.is_some() {
            let source = format!("Data provided by {}", self.option(crate::lookup::WAY));
            content.push(self.deed_line("Open page", "", cx, Self::open_person));
            content.push(remark(source).into_any_element());
        } else if !facts.words.is_empty() {
            content.push(remark(facts.words.clone()).into_any_element());
            content.push(self.deed_line("Callbook settings", "", cx, |s| s.open_settings(PAGE)));
        }
        content.push(self.deed_line("Log contact", "", cx, Self::log_looked_up));
        for id in &facts.earlier {
            let Some(c) = self.contact_by_id(id) else {
                continue;
            };
            let id = id.clone();
            let about = joined([c.band.clone(), c.mode.clone()]);
            content.push(
                entry(gpui::SharedString::from(format!("earlier {id}")))
                    .child(two_lines(c.date.clone(), about))
                    .child(more(""))
                    .on_click(Self::act(cx, move |s| s.open_logged(&id)))
                    .into_any_element(),
            );
        }
        self.rolls("person", title, content, cx)
    }
}
