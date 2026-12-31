// SPDX-License-Identifier: MPL-2.0

//! The awards with what the logbook has of them, and who is behind a callsign. The parts of one award are in
//! `award_parts.rs`, own awards in `own_awards.rs`.

use gpui::{AnyElement, Context, Div, Stateful, div, px, relative, rgb};
use perfect_sdr_entity::{Award, Kind, List, Proof};

use super::*;
use crate::award_grid::{done_bar, thin_bar};
use crate::award_overview::{
    FIND_AWARD, LISTED, Listed, MOST, OVERVIEW_HELP, SHOWN_PARTS, WAY, log_words, part_word, plain,
    step_words,
};
use crate::awards::{BAND, COUNTRIES, DAYS, DELETED, MODE, ONE, OWN, PROOFS, SHOWN, VIEW, day_of};
use crate::lookup::FIND;
use crate::words::prelude::*;

/// The sign on a button that leads back.
const BACK: &str = "\u{2039}";

impl Station {
    pub(super) fn awards_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let upright = self.is_upright();
        let roomy = self.window.0 >= wide(1400.0);
        let view = self.option(VIEW);
        let looked_up = self.lookup.shown.clone();
        let aside = looked_up.is_none() && [COUNTRIES, OWN].contains(&view);
        let search = self.search_field(FIND, "Look up a callsign", 230.0, cx);
        let head =
            match aside {
                true => self
                    .head(None, cx)
                    .child(
                        pill("back to awards", format!("{BACK} Awards"), false)
                            .on_click(Self::act(cx, Self::show_award_overview)),
                    )
                    .child(
                        bold(match view {
                            COUNTRIES => "Country list",
                            _ => "Set up awards",
                        })
                        .flex_none()
                        .ml(px(tight(6.0)))
                        .text_size(px(letters(22.0)))
                        .text_color(rgb(hue().text_strong)),
                    )
                    .child(div().flex_1())
                    .child(search),
                false => {
                    self.shared_head("Awards", super::set_up::AWARDS, cx)
                        .children(roomy.then(|| dim(log_words(self)).min_w_0().truncate()))
                        .child(div().flex_1())
                        .child(search)
                        .child(
                            pictured("country list", "globe", "Country list", false)
                                .on_click(Self::act(cx, |s| s.show_countries(0))),
                        )
                        .child(pictured("set up awards", "dsp", "Set up", false).on_click(
                            Self::act(cx, |s| {
                                s.close_lookup();
                                s.set_option(VIEW, OWN);
                            }),
                        ))
                }
            };
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)));
        let list_width = wide(if self.award_pane_shown() {
            250.0
        } else {
            300.0
        });
        let split = |list: Div, beside: Div, body: Div| match upright {
            true => body
                .flex_col()
                .child(list.flex_none().h(relative(0.3)))
                .child(beside.flex_1()),
            false => body
                .child(list.flex_none().w(px(list_width)))
                .child(beside.flex_1().min_w_0()),
        };
        let body = match (looked_up, view) {
            (Some(call), _) => split(self.awards_list(cx), self.person_card(&call, cx), body),
            (_, COUNTRIES) => body.child(self.countries_card(cx).flex_1().min_w_0()),
            (_, OWN) => self.award_setup(body, cx),
            (_, ONE) => {
                let list = self.awards_list(cx);
                let pane = self.award_pane_shown().then(|| self.award_thing_pane(cx));
                let award = self.award_card(cx);
                let beside = row()
                    .items_stretch()
                    .min_h_0()
                    .gap(px(tight(10.0)))
                    .child(award.flex_1().min_w_0())
                    .children(pane);
                split(list, beside, body)
            }
            _ => body.child(self.awards_overview(cx)),
        };
        vec![head.into_any_element(), body.into_any_element()]
    }

    // The first page

    /// The sample stays separate from the log and from the award scores.
    fn first_award(&self, cx: &mut Context<Self>) -> Div {
        let example =
            column()
                .flex_1()
                .min_w(px(wide(230.0)))
                .gap(px(tight(12.0)))
                .rounded(px(tight(12.0)))
                .bg(rgb(hue().header))
                .p(px(tight(16.0)))
                .child(
                    row()
                        .gap(px(tight(8.0)))
                        .child(bold("Example progress"))
                        .child(div().flex_1())
                        .child(headline("2 / 6")),
                )
                .child(
                    row().gap(px(tight(5.0))).children(
                        ["AF", "AS", "EU", "NA", "OC", "SA"]
                            .into_iter()
                            .map(|code| {
                                let active = matches!(code, "AS" | "EU");
                                column()
                                    .flex_1()
                                    .items_center()
                                    .gap(px(tight(6.0)))
                                    .child(div().w_full().h(px(tight(6.0))).rounded_full().bg(rgb(
                                        if active { hue().selected } else { hue().button },
                                    )))
                                    .child(dim(code).text_size(px(small())))
                            }),
                    ),
                )
                .child(
                    dim("Asia and Europe confirmed, four continents to go.")
                        .whitespace_normal()
                        .text_size(px(small())),
                );
        let actions = row()
            .flex_wrap()
            .gap(px(tight(8.0)))
            .child(
                pill("first award", "Explore WAC", true)
                    .on_click(Self::act(cx, |s| s.choose_award("wac"))),
            )
            .child(
                pill("award guide", "Open the guide", false).on_click(Self::act(cx, |s| {
                    s.do_award_step(&crate::award_overview::Deed::Guide)
                })),
            );
        let intro = column()
            .flex_1()
            .min_w(px(wide(300.0)))
            .gap(px(tight(10.0)))
            .child(dim("First goal").text_size(px(small())))
            .child(
                headline(crate::words::raw("WAC · Worked All Continents"))
                    .text_size(px(letters(21.0))),
            )
            .child(
                dim(
                    "Log one contact on each of six continents and confirm it by QSL card or LoTW.",
                )
                .whitespace_normal(),
            )
            .child(actions);
        card().flex_none().child(
            row()
                .flex_wrap()
                .gap(px(tight(20.0)))
                .child(icon("award", wide(48.0), hue().text_strong))
                .child(intro)
                .child(example),
        )
    }

    /// A question, its answer in a few words, and the lines behind it.
    fn award_answer(
        &self,
        picture: &'static str,
        question: &'static str,
        answer: String,
        lines: Vec<AnyElement>,
    ) -> Div {
        card()
            .flex_1()
            .min_w_0()
            .gap(px(tight(4.0)))
            .child(
                row()
                    .gap(px(tight(7.0)))
                    .child(icon(picture, wide(17.0), hue().text_soft))
                    .child(dim(question).text_size(px(small()))),
            )
            .child(headline(answer).flex_none().pb(px(tight(6.0))))
            .children(lines)
    }

    /// A line of an answer: a mark, two lines of words, and a button.
    fn answer_line(
        mark: Option<Div>,
        title: Div,
        words: String,
        button: Option<Stateful<Div>>,
    ) -> Div {
        row()
            .flex_none()
            .py(px(tight(8.0)))
            .gap(px(tight(10.0)))
            .border_t_1()
            .border_color(rgb(hue().line))
            .children(mark)
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(title)
                    .child(dim(words).text_size(px(small()))),
            )
            .children(button)
    }

    fn round_mark(content: impl IntoElement + 'static, back: u32) -> Div {
        row()
            .flex_none()
            .size(px(sized(28.0, 22.0)))
            .justify_center()
            .rounded_full()
            .bg(rgb(back))
            .text_size(px(small()))
            .font_weight(BOLD)
            .text_color(rgb(hue().text_strong))
            .child(content)
    }

    fn awards_overview(&self, cx: &mut Context<Self>) -> Div {
        let o = self.award_overview();
        let upright = self.is_upright();
        let summary = if self.show_first_award(&o) {
            self.first_award(cx)
        } else {
            self.award_answers(&o, upright, cx)
        };
        let page = column()
            .id("awards overview")
            .size_full()
            .overflow_y_scroll()
            .gap(px(tight(10.0)))
            .child(summary)
            .child(self.all_awards_card(cx));
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.scrolls("awards overview", page, cx))
    }

    fn award_answers(
        &self,
        o: &crate::award_overview::Overview,
        upright: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let more = |count: usize| {
            (count > MOST).then(|| {
                dim(format!("and {} more below", count - MOST))
                    .flex_none()
                    .text_size(px(small()))
                    .into_any_element()
            })
        };
        let mut earned: Vec<AnyElement> = Vec::new();
        for (i, e) in o.earned.iter().take(MOST).enumerate() {
            let (id, link) = (e.id.clone(), e.link.clone());
            let button = match e.to_apply && !link.is_empty() {
                true => chip(("how to apply", i), "How to apply", false)
                    .on_click(Self::act(cx, move |s| s.open_rules(&link))),
                false => chip(("open earned", i), "Open", false).on_click(Self::act(cx, {
                    let id = id.clone();
                    move |s| s.choose_award(&id)
                })),
            };
            let title = bold(format!("{} \u{b7} {}", e.short, e.name))
                .id(("earned", i))
                .truncate()
                .cursor_pointer()
                .on_click(Self::act(cx, move |s| s.choose_award(&id)));
            let tick = Self::round_mark(
                icon("check", sized(16.0, 13.0), hue().text_strong),
                crate::award_grid::GREEN,
            );
            let line = row()
                .flex_none()
                .py(px(tight(8.0)))
                .gap(px(tight(10.0)))
                .border_t_1()
                .border_color(rgb(hue().line))
                .child(tick)
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(title)
                        .child(dim(e.words.clone()).text_size(px(small()))),
                )
                .child(button);
            earned.push(line.into_any_element());
        }
        if earned.is_empty() {
            earned.push(
                dim("An award is earned when every contact it asks for is confirmed.")
                    .into_any_element(),
            );
        }
        earned.extend(more(o.earned.len()));
        let mut near: Vec<AnyElement> = Vec::new();
        for (i, n) in o.near.iter().enumerate() {
            let id = n.id.clone();
            let line = column()
                .id(("near", i))
                .flex_none()
                .py(px(tight(8.0)))
                .gap(px(tight(5.0)))
                .border_t_1()
                .border_color(rgb(hue().line))
                .cursor_pointer()
                .child(
                    row()
                        .gap(px(tight(8.0)))
                        .child(bold(n.short.clone()).flex_none())
                        .child(dim(n.name.clone()).flex_1().min_w_0().truncate())
                        .child(
                            bold(n.have.to_string())
                                .flex_none()
                                .text_size(px(normal() + 3.0))
                                .text_color(rgb(hue().text_strong)),
                        )
                        .child(dim(format!("of {}", n.need)).flex_none()),
                )
                .child(thin_bar(n.part))
                .child(dim(n.words.clone()).text_size(px(small())))
                .on_click(Self::act(cx, move |s| s.choose_award(&id)));
            near.push(line.into_any_element());
        }
        if near.is_empty() {
            near.push(
                dim("Awards show here as soon as the logbook has contacts for them.")
                    .into_any_element(),
            );
        }
        let steps = o.steps.iter().enumerate().map(|(i, step)| {
            let deed = step.deed.clone();
            let button = chip(("award step", i), step.deed.label(), i == 0)
                .on_click(Self::act(cx, move |s| s.do_award_step(&deed)));
            Self::answer_line(
                Some(Self::round_mark((i + 1).to_string(), hue().button)),
                bold(step.title.clone()),
                step.words.clone(),
                Some(button),
            )
            .into_any_element()
        });
        let steps: Vec<AnyElement> = steps.collect();
        let answers = [
            self.award_answer("globe", "What am I close to?", o.near_words(), near),
            self.award_answer("clock", "What do I do next?", o.steps_words(), steps),
            self.award_answer("award", "What have I got?", o.earned_words(), earned),
        ];
        match upright {
            true => column()
                .flex_none()
                .gap(px(tight(10.0)))
                .children(answers.map(|a| a.flex_none())),
            false => row()
                .flex_none()
                .items_stretch()
                .gap(px(tight(10.0)))
                .children(answers),
        }
    }

    /// Every award in its group, with how far it is.
    fn all_awards_card(&self, cx: &mut Context<Self>) -> Div {
        let groups = self.listed_awards();
        let columns = match self.window.0 {
            w if w >= wide(1500.0) => 4,
            w if w >= wide(1100.0) => 3,
            w if w >= wide(700.0) => 2,
            _ => 1,
        };
        let count: usize = groups.iter().map(|g| g.1.len()).sum();
        let mut filled: Vec<(usize, Vec<AnyElement>)> = (0..columns).map(|_| (0, vec![])).collect();
        for (group, awards) in &groups {
            let shortest = (0..columns).min_by_key(|c| filled[*c].0).unwrap_or(0);
            let into = &mut filled[shortest];
            into.0 += awards.len() + 1;
            into.1.push(
                bold(*group)
                    .flex_none()
                    .mt(px(tight(10.0)))
                    .px(px(tight(10.0)))
                    .py(px(tight(7.0)))
                    .rounded(px(tight(7.0)))
                    .bg(rgb(hue().header))
                    .text_size(px(small()))
                    .into_any_element(),
            );
            for award in awards {
                into.1.push(self.listed_award_line(award, cx));
            }
        }
        let head = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(8.0)))
            .child(headline("All awards").flex_none())
            .child(self.option_segments(LISTED, cx))
            .children(self.info(OVERVIEW_HELP, cx))
            .child(div().flex_1())
            .child(self.award_filters(cx))
            .child(self.search_field(FIND_AWARD, "Find an award", 190.0, cx));
        let empty = (count == 0).then(|| dim("No award fits.").flex_none());
        card().flex_none().child(head).children(empty).child(
            row()
                .flex_none()
                .items_start()
                .gap(px(tight(24.0)))
                .children(
                    filled
                        .into_iter()
                        .map(|c| column().flex_1().min_w_0().children(c.1)),
                ),
        )
    }

    fn listed_award_line(&self, award: &Listed, cx: &mut Context<Self>) -> AnyElement {
        let id = award.id.clone();
        let words = match award.done {
            true => "Complete".to_string(),
            false => award.words.clone(),
        };
        column()
            .id(SharedString::from(format!("listed {id}")))
            .flex_none()
            .py(px(tight(7.0)))
            .gap(px(tight(5.0)))
            .rounded(px(tight(7.0)))
            .cursor_pointer()
            .px(px(tight(9.0)))
            .hover(|d| d.bg(rgb(hue().header)))
            .child(
                row()
                    .gap(px(tight(8.0)))
                    .child(bold(award.short.clone()).flex_none())
                    .child(
                        dim(award.name.clone())
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(small())),
                    )
                    .children(
                        (award.started || award.done)
                            .then(|| div().flex_none().text_size(px(small())).child(words)),
                    ),
            )
            .children((award.started || award.done).then(|| match award.done {
                true => done_bar(),
                false => thin_bar(award.part),
            }))
            .on_click(Self::act(cx, move |s| s.choose_award(&id)))
            .into_any_element()
    }

    /// Which contacts count.
    fn award_filters(&self, cx: &mut Context<Self>) -> Div {
        let filter = |key: &'static str, name: &str| {
            let chosen = self.option(key);
            let label = match chosen {
                "All" => format!("{name} {DOWN}"),
                chosen => format!("{chosen} {DOWN}"),
            };
            pill(key, label, chosen != "All")
        };
        let (band, mode) = (filter(BAND, "All bands"), filter(MODE, "All modes"));
        let words = self.award_days_words();
        let days = pill(DAYS, "", words != "All years")
            .child(words)
            .child(div().text_color(rgb(hue().text_dim)).child(DOWN));
        row()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(self.list_button(BAND, band, cx))
            .child(self.list_button(MODE, mode, cx))
            .child(self.sheet_button(DAYS, Sheet::AwardDays, days, cx))
            .children(self.own_pill(cx))
    }

    /// A field to search with, and its info button.
    pub(super) fn search_field(
        &self,
        name: &'static str,
        words: &'static str,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let editing = self.editing == Some(name);
        let typed = crate::words::raw(self.text(name));
        let blank = typed.is_empty() && !editing;
        let field = row()
            .id(name)
            .relative()
            .w(px(wide(width)))
            .h(px(tight(44.0)))
            .px(px(tight(14.0)))
            .gap(px(tight(8.0)))
            .rounded(px(tight(12.0)))
            .bg(rgb(match name {
                FIND => hue().header,
                _ => hue().button,
            }))
            .overflow_hidden()
            .whitespace_nowrap()
            .cursor_pointer()
            .when(editing, |d| {
                d.border_1().border_color(rgb(hue().text_strong))
            })
            .text_field(name)
            .named(words)
            .valued(typed.clone())
            .children(editing.then(|| self.typed_place(name)))
            .child(icon("zoom", wide(19.0), hue().text_dim))
            .child(match blank {
                true => dim(words).into_any_element(),
                false => self.typed_text(name, cx),
            })
            .on_click(Self::act(cx, move |s| s.edit(name)));
        row()
            .flex_none()
            .gap(px(tight(6.0)))
            .children(self.info(name, cx))
            .child(field)
    }

    fn awards_list(&self, cx: &mut Context<Self>) -> Div {
        let all = self.awards();
        let hidden = self.hidden_awards();
        let filter = self.award_filter();
        let open = self.open_award().map(|a| a.id);
        let open = open.filter(|_| self.lookup.shown.is_none());
        let shown = all.0.iter().filter(|a| !hidden.contains(&a.id));
        let lines = shown.map(|award| {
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
                .when(on, |d| d.bg(rgb(hue().button)).pressed(true))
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
                .child(thin_bar(self.award_part(award, &tally)))
                .on_click(Self::act(cx, move |s| s.choose_award(&id)))
                .into_any_element()
        });
        let lines: Vec<_> = lines.collect();
        let list = column()
            .id("awards")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(lines);
        let back = chip("award overview", format!("{BACK} Overview"), false)
            .flex_none()
            .w_full()
            .on_click(Self::act(cx, Self::show_award_overview));
        card()
            .min_h_0()
            .p(px(tight(8.0)))
            .child(back)
            .child(self.scrolls("awards", list, cx))
    }

    fn award_card(&mut self, cx: &mut Context<Self>) -> Div {
        let Some(award) = self.open_award() else {
            return card().child(dim("Choose an award."));
        };
        let tally = self.tally(&award, self.award_filter());
        let rules = award.link.clone();
        let files = chip("award files", "", false).child(format!("Save or print {DOWN}"));
        let title = row()
            .flex_none()
            .gap(px(tight(10.0)))
            .child(
                bold(award.short.clone())
                    .flex_none()
                    .text_size(px(letters(21.0)))
                    .text_color(rgb(hue().text_strong)),
            )
            .child(dim(award.name.clone()).min_w_0().truncate())
            .children(self.year_of_award(&award).map(|y| dim(y).flex_none()))
            .child(div().flex_1())
            .children(award.list.map(|list| self.names_button(list, cx)))
            .children((!rules.is_empty()).then(|| {
                chip("rules", "Rules", false).on_click(Self::act(cx, move |s| s.open_rules(&rules)))
            }))
            .child(self.sheet_button("award files", Sheet::AwardFiles, files, cx))
            .children(self.info("Award", cx));
        let done = tally.is_done(&award);
        let sum = row()
            .flex_none()
            .gap(px(tight(12.0)))
            .child(div().flex_1().min_w_0().child(match done {
                true => done_bar(),
                false => thin_bar(self.award_part(&award, &tally)),
            }))
            .child(bold(self.award_sum_words(&award)).flex_none())
            .children(done.then(|| dim("Complete").flex_none()));
        let filters = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(7.0)))
            .child(self.award_filters(cx))
            .child(self.award_proofs_bar(&award, cx));
        let shown = self.option(SHOWN);
        let waiting = self.award_view();
        let waiting = (shown == crate::award_lists::NEED_QSL)
            .then(|| self.award_line_counts(&award, &waiting, crate::award_lists::LIST))
            .and_then(|counts| counts.iter().find(|c| c.0 == shown).map(|c| c.1))
            .filter(|count| *count > 0);
        let note = waiting.map(|count| {
            row()
                .flex_none()
                .px(px(tight(12.0)))
                .py(px(tight(8.0)))
                .gap(px(tight(10.0)))
                .rounded(px(tight(10.0)))
                .bg(clear(crate::award_grid::AMBER, 40))
                .child(div().flex_1().min_w_0().child(match count {
                    1 => "This one is worked, but nobody has confirmed it yet.".to_string(),
                    n => format!("These {n} are worked, but nobody has confirmed them yet."),
                }))
                .child(
                    chip("ask all", "Ask all for a confirmation", MAIN)
                        .on_click(Self::act(cx, Self::ask_for_confirmations)),
                )
        });
        card()
            .min_h_0()
            .child(title)
            .child(dim(award.about.clone()).flex_none())
            .child(sum)
            .child(filters)
            .child(self.award_way(&award, cx))
            .children(note)
            .child(self.award_parts_bar(&award, cx))
            .child(self.award_part_shown(&award, cx))
    }

    /// The way of a thing through the award, as boxes that list what they count.
    fn award_way(&self, award: &Award, cx: &mut Context<Self>) -> Div {
        use crate::award_lists::{CONTACTS, LIST, MAP, NEED_QSL, PART};
        let view = self.award_view();
        let part = match self.option(PART) {
            CONTACTS => CONTACTS,
            MAP => MAP,
            _ => LIST,
        };
        let counts = self.award_line_counts(award, &view, part);
        let known = self.row_named(award, view.base, &view.row).totals;
        let count = |shown: &str| counts.iter().find(|c| c.0 == shown).map_or(0, |c| c.1);
        let mut order: Vec<&'static str> = Vec::new();
        if known.missing.is_some() && part != CONTACTS {
            order.push(crate::awards::MISSING);
        }
        order.extend(["Worked", NEED_QSL, "Confirmed"]);
        if crate::award_marks::has_credits(award) {
            order.extend(["Not submitted", "Submitted", "Granted"]);
        }
        let mut boxes: Vec<AnyElement> = Vec::new();
        for (i, shown) in order.into_iter().enumerate() {
            let (on, n) = (view.shown == shown, count(shown));
            let (back, text, soft) = match on {
                true => (hue().selected, hue().selected_text, hue().selected_text),
                false => (hue().button, hue().text_strong, hue().text_dim),
            };
            let waits = shown == NEED_QSL && n > 0 && !on;
            if i > 0 {
                let apart = shown == "Worked" && boxes.len() == 1;
                boxes.push(
                    row()
                        .flex_none()
                        .w(px(tight(if apart { 10.0 } else { 16.0 })))
                        .justify_center()
                        .text_color(rgb(hue().text_faint))
                        .children((!apart).then_some(MORE))
                        .into_any_element(),
                );
            }
            boxes.push(
                column()
                    .id(SharedString::from(format!("way {shown}")))
                    .flex_1()
                    .min_w_0()
                    .px(px(tight(11.0)))
                    .py(px(tight(8.0)))
                    .rounded(px(tight(10.0)))
                    .bg(rgb(back))
                    .cursor_pointer()
                    .pressed(on)
                    .named(format!("{}, {n}", plain(shown)))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(small()))
                            .text_color(rgb(soft))
                            .child(plain(shown)),
                    )
                    .child(
                        bold(n.to_string())
                            .text_size(px(letters(21.0)))
                            .line_height(px(wide(26.0)))
                            .text_color(rgb(if waits {
                                crate::award_grid::AMBER
                            } else {
                                text
                            })),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(small() - 1.0))
                            .text_color(rgb(soft))
                            .opacity(0.8)
                            .child(step_words(shown)),
                    )
                    .on_click(Self::act(cx, move |s| s.press_award_step(shown)))
                    .into_any_element(),
            );
        }
        row()
            .flex_none()
            .items_stretch()
            .children(boxes)
            .children(self.info(WAY, cx))
    }

    /// The parts of the open award. The table of bands is in the lines of the list, and stays a part of its own for
    /// whoever opens it by the search or a tool.
    fn award_parts_bar(&self, award: &Award, cx: &mut Context<Self>) -> Div {
        use crate::award_lists::{MATRIX, PART};
        let open = self.option(PART);
        let mut parts: Vec<&'static str> = SHOWN_PARTS.to_vec();
        if open == MATRIX {
            parts.push(MATRIX);
        }
        let parts: Vec<_> = parts
            .into_iter()
            .map(|p| (p, part_word(award, p)))
            .collect();
        let segments = Self::segments(PART, parts, Some(open), cx, |s, part| {
            s.set_option(PART, part);
        });
        row()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(segments)
            .children(self.info(PART, cx))
    }

    // Everything that is set up once

    fn award_setup(&self, body: Div, cx: &mut Context<Self>) -> Div {
        let upright = self.is_upright();
        let (counts, list, own) = (
            self.award_setup_card(cx),
            self.own_awards_list(cx),
            self.own_award_card(cx),
        );
        match upright {
            true => body
                .flex_col()
                .child(
                    row()
                        .flex_none()
                        .h(relative(0.5))
                        .items_stretch()
                        .gap(px(tight(10.0)))
                        .child(counts.flex_1().min_w_0())
                        .child(list.flex_1().min_w_0()),
                )
                .child(own.flex_1()),
            false => body
                .child(counts.flex_none().w(px(wide(380.0))))
                .child(list.flex_none().w(px(wide(330.0))))
                .child(own.flex_1().min_w_0()),
        }
    }

    /// What counts as confirmed, and the lists that the awards read.
    fn award_setup_card(&self, cx: &mut Context<Self>) -> Div {
        let usual = self.awards.proofs.is_none();
        let now = self.awards.proofs.unwrap_or_default();
        let as_award = chip("usual proofs", "As each award says", usual)
            .on_click(Self::act(cx, |s| s.awards.proofs = None));
        let proofs = Proof::ALL.map(|proof| {
            let label = crate::own_awards::choice_words("confirm", proof.label());
            let on = !usual && now.has(proof);
            chip(proof.label(), label, on).on_click(Self::act(cx, move |s| {
                let now = s.awards.proofs.unwrap_or_default();
                s.awards.proofs = Some(now.with(proof, !now.has(proof)));
            }))
        });
        let deleted = !self.awards.current_only;
        let deleted = line()
            .id("line deleted countries")
            .cursor_pointer()
            .child(
                self.label("Countries that no longer exist", DELETED, cx)
                    .flex_1(),
            )
            .child(
                checkbox(DELETED, deleted)
                    .on_click(Self::act(cx, move |s| s.awards.current_only = deleted)),
            );
        let country_file = line()
            .child(two_lines(
                "Countries and prefixes",
                self.country_file_words(),
            ))
            .child(
                chip("newest country file", "Load the newest", false)
                    .on_click(Self::act(cx, Self::renew_countries)),
            );
        let names = List::ALL.map(|list| {
            let state = match (self.is_loading_names(), self.names_of(list)) {
                (Some(l), _) if l == list => "Loading".to_string(),
                (_, None) => "Not loaded".to_string(),
                (_, Some(names)) => format!("{} names", names.len()),
            };
            let loaded = self.names_of(list).is_some();
            let id = SharedString::from(format!("names {}", list.label()));
            line()
                .child(two_lines(
                    match list {
                        List::Iota => "Islands (IOTA)",
                        List::Pota => "Parks (POTA)",
                        List::Sota => "Summits (SOTA)",
                        List::Wwff => "Nature parks (WWFF)",
                        List::Jcc => "Cities of Japan (JCC)",
                        List::Jcg => "Districts of Japan (JCG)",
                    },
                    state,
                ))
                .child(
                    chip(id, if loaded { "Load again" } else { "Load" }, false).on_click(
                        Self::act(cx, move |s| {
                            if let Err(e) = s.load_names(list) {
                                s.say(e);
                            }
                        }),
                    ),
                )
        });
        let more = [
            (
                "Clubs and their members",
                "Lists of members, and the most wanted countries of Club Log",
                2,
            ),
            (
                "Special callsigns",
                "Stations whose callsign does not show their country",
                1,
            ),
        ]
        .map(|(name, about, part)| {
            line().child(two_lines(name, about)).child(
                chip(name, "Open", false).on_click(Self::act(cx, move |s| s.show_countries(part))),
            )
        });
        let content = column()
            .id("award setup")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(tight(4.0)))
            .child(
                row()
                    .flex_none()
                    .child(headline("What counts as confirmed").flex_1())
                    .children(self.info(PROOFS, cx)),
            )
            .child(
                dim("Each award has its own rules. Change this only to count differently.")
                    .flex_none()
                    .text_size(px(small())),
            )
            .child(
                wrap(std::iter::once(as_award).chain(proofs))
                    .flex_none()
                    .py(px(tight(6.0))),
            )
            .child(deleted)
            .child(
                headline("Lists that the awards need")
                    .flex_none()
                    .pt(px(tight(14.0))),
            )
            .child(country_file)
            .child(self.option_row("Renew by itself", crate::country_data::RENEW, cx))
            .children(names)
            .children(more);
        card()
            .min_h_0()
            .child(self.scrolls("award setup", content, cx))
    }

    /// Which confirmations count, and whether deleted countries do.
    fn award_proofs_bar(&self, award: &Award, cx: &mut Context<Self>) -> Div {
        let now = self.proofs_for(award);
        let of = award.clone();
        let proofs = Proof::ALL.map(|proof| {
            let of = of.clone();
            let label = crate::own_awards::choice_words("confirm", proof.label());
            chip(proof.label(), label, now.has(proof))
                .on_click(Self::act(cx, move |s| s.switch_award_proof(&of, proof)))
        });
        let usual = self.awards.proofs.is_some().then(|| {
            chip("usual proofs", "As the award says", false)
                .on_click(Self::act(cx, |s| s.awards.proofs = None))
        });
        let deleted = (award.counts == Kind::Entity).then(|| {
            let on = !self.awards.current_only;
            chip(DELETED, "Deleted countries", on)
                .on_click(Self::act(cx, move |s| s.awards.current_only = on))
        });
        let has_deleted = deleted.is_some();
        row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(7.0)))
            .child(self.label("Confirmed by", PROOFS, cx).flex_none())
            .children(proofs)
            .children(usual)
            .children(has_deleted.then(|| div().w(px(tight(10.0)))))
            .children(deleted)
            .children(has_deleted.then(|| self.info(DELETED, cx)).flatten())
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

    /// The years to choose from, and fields for any other days.
    pub(super) fn award_days_sheet(&self, cx: &mut Context<Self>) -> Div {
        use crate::awards::{FROM, TO};
        let (from, to) = (
            self.text(FROM).trim().to_string(),
            self.text(TO).trim().to_string(),
        );
        let all = from.is_empty() && to.is_empty();
        let every = chip("every year", "All years", all)
            .on_click(Self::act(cx, |s| s.set_award_days("", "")));
        let years = self.award_years().into_iter().map(|year| {
            let year = year.to_string();
            let on = from == year && to == year;
            chip(SharedString::from(format!("year {year}")), year.clone(), on)
                .on_click(Self::act(cx, move |s| s.set_award_days(&year, &year)))
        });
        let years: Vec<_> = years.collect();
        let wrong = day_of(&from, false).and(day_of(&to, true)).err();
        column()
            .child(self.sheet_head("Which days count", cx))
            .child(wrap(std::iter::once(every).chain(years)))
            .child(
                row()
                    .gap(px(tight(8.0)))
                    .child(self.named_field("From", FROM, "2026-01-01", cx).flex_1())
                    .child(self.named_field("To", TO, "2026-12-31", cx).flex_1()),
            )
            .children(wrong.map(|w| div().text_color(rgb(hue().transmit_text)).child(w)))
    }
}
