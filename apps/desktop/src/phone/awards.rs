// SPDX-License-Identifier: MPL-2.0

//! The awards on a phone: all of them, one with its totals, lists and matrix, and what counts. Own awards are in
//! `own_awards.rs`.

use gpui::{AnyElement, Context, Div, SharedString, Stateful, div, px, rgb, uniform_list};
use perfect_sdr_entity::{Award, Kind, Proof, Status};

use super::Page;
use super::kit::*;
use crate::award_grid::{Wide, legend, stage_mark, stage_words};
use crate::award_lists::*;
use crate::award_marks::{Mark, has_credits};
use crate::award_overview::{Deed, LISTED, MOST, SHOWN_PARTS, part_word, plain, plain_state};
use crate::award_reports::Form;
use crate::awards::{
    BAND, COUNTRIES, DAYS, DELETED, FROM, MISSING, MODE, OWN, PROOFS, SHOWN, TO, VIEW, day_of,
};
use crate::own_awards::choice_words;
use crate::reader::Rows;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

/// Height of a line of an award.
const LINE: f32 = 56.0;
/// A number of the totals and a mark of the matrix.
const NUMBER: f32 = 74.0;
const MARK: f32 = 44.0;
/// The names in front of them.
const NAMES: f32 = 104.0;
const THINGS: f32 = 140.0;

impl Station {
    /// Opens the page of the award, or of the form. On a larger screen they are there already.
    pub fn show_award_page(&mut self, form: bool) {
        if phone() {
            self.open_page(if form { Page::OwnForm } else { Page::Award });
        }
    }

    pub fn award_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let view = self.option(VIEW);
        let back = (view == OWN || view == COUNTRIES).then(|| {
            segments([chip("back to awards", "\u{2039} Awards", false)
                .on_click(Self::act(cx, Self::show_award_overview))])
        });
        let back = match (view, back) {
            (OWN, Some(back)) => return self.own_awards_page(back, cx),
            (_, back) => back,
        };
        let options = self.award_options_button(cx);
        let title = self.small_title("Awards", Some(options), cx);
        if let (COUNTRIES, Some(back)) = (view, back) {
            let countries = self.countries_phone(cx);
            return column()
                .flex_1()
                .min_h_0()
                .child(title)
                .child(back)
                .child(countries)
                .into_any_element();
        }
        let ways = strip(
            "award ways",
            [
                chip("country list", "Country list", false)
                    .on_click(Self::act(cx, |s| s.set_option(VIEW, COUNTRIES))),
                chip("set up awards", "Set up", false)
                    .on_click(Self::act(cx, |s| s.set_option(VIEW, OWN))),
            ],
        );
        let mut content = vec![
            ways.into_any_element(),
            self.typing_line("Look up", crate::lookup::FIND, "Callsign", cx)
                .into_any_element(),
        ];
        let o = self.award_overview();
        let open = |id: String| {
            move |s: &mut Self| {
                s.choose_award(&id);
                s.open_page(Page::Award);
            }
        };
        content.push(caption("What have I got?").into_any_element());
        content.push(remark(o.earned_words()).into_any_element());
        for (i, e) in o.earned.iter().take(MOST).enumerate() {
            content.push(
                entry(("earned", i))
                    .child(two_lines(
                        format!("{} \u{b7} {}", e.short, e.name),
                        e.words.clone(),
                    ))
                    .child(more(""))
                    .on_click(Self::act(cx, open(e.id.clone())))
                    .into_any_element(),
            );
        }
        content.push(caption("What am I close to?").into_any_element());
        if o.near.is_empty() {
            content.push(remark(o.near_words()).into_any_element());
        }
        for (i, n) in o.near.iter().enumerate() {
            content.push(
                entry(("near", i))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .py(px(9.0))
                            .gap(px(5.0))
                            .child(
                                row()
                                    .gap(px(8.0))
                                    .child(bold(n.short.clone()).flex_1())
                                    .child(format!("{} of {}", n.have, n.need)),
                            )
                            .child(bar(n.part, hue().selected))
                            .child(dim(n.words.clone()).truncate().text_size(px(14.0))),
                    )
                    .child(more(""))
                    .on_click(Self::act(cx, open(n.id.clone())))
                    .into_any_element(),
            );
        }
        content.push(caption("What do I do next?").into_any_element());
        for (i, step) in o.steps.iter().enumerate() {
            let deed = step.deed.clone();
            content.push(
                entry(("award step", i))
                    .child(two_lines(step.title.clone(), step.words.clone()))
                    .child(more(""))
                    .on_click(Self::act(cx, move |s| {
                        s.do_award_step(&deed);
                        if matches!(deed, Deed::Confirm(_) | Deed::Apply(_)) {
                            s.open_page(Page::Award);
                        }
                    }))
                    .into_any_element(),
            );
        }
        content.push(caption("All awards").into_any_element());
        let listed = self.option(LISTED);
        let chips = Self::entries(LISTED).into_iter().map(|c| {
            chip(SharedString::from(format!("listed {c}")), c, c == listed)
                .on_click(Self::act(cx, move |s| s.set_option(LISTED, c)))
        });
        content.push(segments(chips).into_any_element());
        for (group, awards) in self.listed_awards() {
            content.push(caption(group).into_any_element());
            for award in awards {
                let id = award.id.clone();
                let words = match award.done {
                    true => "Complete".to_string(),
                    false => award.words.clone(),
                };
                let color = match award.done {
                    true => crate::award_grid::GREEN,
                    false => hue().selected,
                };
                content.push(
                    entry(SharedString::from(format!("award {id}")))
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
                                        .child(words),
                                )
                                .child(dim(award.name.clone()).truncate().text_size(px(14.0)))
                                .child(bar(if award.done { 1.0 } else { award.part }, color)),
                        )
                        .child(more(""))
                        .on_click(Self::act(cx, open(id)))
                        .into_any_element(),
                );
            }
        }
        self.rolls("award list", title, content, cx)
    }

    fn award_options_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.award_filter() != Default::default();
        chip("award options", "Filter", on)
            .mr(px(12.0))
            .on_click(Self::act(cx, |s| s.open_page(Page::AwardOptions)))
    }

    /// Which contacts count.
    pub fn award_options(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Filter", None, cx);
        let (from, to) = (
            self.text(FROM).trim().to_string(),
            self.text(TO).trim().to_string(),
        );
        let every = chip("every year", "All years", from.is_empty() && to.is_empty())
            .on_click(Self::act(cx, |s| s.set_award_days("", "")));
        let years = self.award_years().into_iter().map(|year| {
            let year = year.to_string();
            let on = from == year && to == year;
            chip(SharedString::from(format!("year {year}")), year.clone(), on)
                .on_click(Self::act(cx, move |s| s.set_award_days(&year, &year)))
        });
        let years: Vec<_> = std::iter::once(every).chain(years).collect();
        let wrong = day_of(&from, false).and(day_of(&to, true)).err();
        let mut content = vec![
            self.option_line("Band", BAND, cx),
            self.option_line("Mode", MODE, cx),
            div()
                .flex_none()
                .px(px(20.0))
                .pt(px(12.0))
                .child(self.label("Which days count", DAYS, cx))
                .into_any_element(),
            strip("years", years).into_any_element(),
            self.typing_line("From", FROM, "2026-01-01", cx)
                .into_any_element(),
            self.typing_line("To", TO, "2026-12-31", cx)
                .into_any_element(),
        ];
        content.extend(wrong.map(|w| {
            remark(w)
                .text_color(rgb(hue().transmit_text))
                .into_any_element()
        }));
        if let Some(award) = self.open_award() {
            let now = self.proofs_for(&award);
            content.push(
                div()
                    .flex_none()
                    .px(px(20.0))
                    .pt(px(12.0))
                    .child(self.label("Confirmed by", PROOFS, cx))
                    .into_any_element(),
            );
            for proof in Proof::ALL {
                let award = award.clone();
                let label = choice_words("confirm", proof.label());
                content.push(
                    Self::tick_line(proof.label(), label, "", now.has(proof))
                        .pressed(now.has(proof))
                        .on_click(Self::act(cx, move |s| s.switch_award_proof(&award, proof)))
                        .into_any_element(),
                );
            }
            if self.awards.proofs.is_some() {
                content.push(
                    entry("usual proofs")
                        .child("As the award says")
                        .on_click(Self::act(cx, |s| s.awards.proofs = None))
                        .into_any_element(),
                );
            }
        }
        let deleted = !self.awards.current_only;
        content.push(
            entry(DELETED)
                .role(Role::Switch)
                .pressed(deleted)
                .named(DELETED)
                .child(self.label(DELETED, DELETED, cx).flex_1())
                .child(toggle(deleted))
                .on_click(Self::act(cx, move |s| s.awards.current_only = deleted))
                .into_any_element(),
        );
        self.rolls("award options", title, content, cx)
    }

    pub fn award_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(award) = self.open_award() else {
            return self.award_list(cx);
        };
        let options = self.award_options_button(cx);
        let title = self.small_title(award.short.clone(), Some(options), cx);
        let open = self.option(PART);
        let shown = SHOWN_PARTS.into_iter();
        let shown = shown.chain((open == MATRIX).then_some(MATRIX));
        let parts = segments(shown.map(|p| {
            chip(
                SharedString::from(format!("part {p}")),
                match p {
                    // There is no room for more beside the three others.
                    crate::award_lists::TOTALS => "By band",
                    p => part_word(&award, p),
                },
                p == open,
            )
            .on_click(Self::act(cx, move |s| s.set_option(PART, p)))
        }));
        let tally = self.tally(&award, self.award_filter());
        let sum = row()
            .flex_none()
            .px(px(20.0))
            .pb(px(6.0))
            .gap(px(12.0))
            .child(
                gpui::div()
                    .flex_1()
                    .min_w_0()
                    .child(match tally.is_done(&award) {
                        true => bar(1.0, crate::award_grid::GREEN),
                        false => bar(self.award_part(&award, &tally), hue().selected),
                    }),
            )
            .child(bold(self.award_sum_words(&award)).flex_none());
        let part = match open {
            LIST => self.award_things_phone(&award, cx),
            CONTACTS => self.award_contacts_phone(&award, cx),
            MATRIX => self.award_matrix_phone(&award, cx),
            MAP => self.award_map_phone(&award, cx),
            _ => self.award_totals_phone(&award, cx),
        };
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(sum)
            .child(parts)
            .child(part)
            .into_any_element()
    }

    /// What does not belong to a number: rules, names and files.
    fn award_strip(&self, award: &Award, cx: &mut Context<Self>) -> Stateful<Div> {
        let rules = award.link.clone();
        let rules = (!rules.is_empty()).then(|| {
            chip("rules", "Rules", false).on_click(Self::act(cx, move |s| s.open_rules(&rules)))
        });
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
        let files = chip("award files", "Save or print", false)
            .on_click(Self::act(cx, |s| s.open_page(Page::AwardFiles)));
        let all: Vec<_> = std::iter::once(files).chain(rules).chain(names).collect();
        strip("award strip", all)
    }

    // Totals

    fn award_totals_phone(&self, award: &Award, cx: &mut Context<Self>) -> Div {
        let rows = self.award_rows(award, self.award_filter());
        let need = NAMES + COLUMNS.len() as f32 * NUMBER + 110.0;
        let head = row()
            .relative()
            .flex_none()
            .h(px(44.0))
            .text_size(px(13.0))
            .line_height(px(15.0))
            .text_color(rgb(hue().text_dim))
            .child(div().flex_none().w(px(NAMES)))
            .children(COLUMNS.map(|c| {
                row()
                    .flex_none()
                    .w(px(NUMBER))
                    .pr(px(10.0))
                    .justify_end()
                    .text_right()
                    .child(div().min_w_0().whitespace_normal().child(plain(c)))
            }))
            .child(div().pl(px(10.0)).child("How far"))
            .child(self.stays_left(Wide::Totals, NAMES, hue().background));
        let lines = rows.iter().enumerate().map(|(i, r)| {
            let numbers = self.award_counts(r).into_iter().skip(1).map(|(shown, n)| {
                let known = shown != MISSING || r.totals.missing.is_some();
                let label = r.label.clone();
                row()
                    .id(SharedString::from(format!("{label} {shown}")))
                    .flex_none()
                    .w(px(NUMBER))
                    .h_full()
                    .pr(px(10.0))
                    .justify_end()
                    .when(n == 0, |d| d.text_color(rgb(hue().text_faint)))
                    .when(known, |d| {
                        d.child(n.to_string())
                            .cursor_pointer()
                            .named(format!("{label}, {shown}, {n}"))
                            .on_click(Self::act(cx, move |s| s.open_award_number(&label, shown)))
                    })
            });
            let numbers: Vec<_> = numbers.collect();
            let class = self.class_of_row(award, r).map(|(words, part)| {
                column()
                    .w(px(96.0))
                    .gap(px(4.0))
                    .whitespace_nowrap()
                    .text_size(px(13.0))
                    .line_height(px(15.0))
                    .child(words)
                    .child(bar(part, hue().selected).h(px(5.0)))
            });
            row()
                .relative()
                .flex_none()
                .h(px(46.0))
                .border_b_1()
                .border_color(rgb(hue().line))
                .when(i < 4, |d| d.font_weight(MEDIUM))
                .child(div().flex_none().w(px(NAMES)))
                .children(numbers)
                .child(div().pl(px(10.0)).children(class))
                .child(
                    self.stays_left(Wide::Totals, NAMES, hue().background)
                        .pl(px(16.0))
                        .child(div().truncate().child(r.label.clone())),
                )
                .into_any_element()
        });
        let lines: Vec<_> = lines.collect();
        let table = column().child(head).children(lines);
        let table = self
            .sideways(Wide::Totals, need, table)
            .flex_none()
            .w_full();
        let content = [
            remark(match self.year_of_award(award) {
                Some(year) => format!("{year}. {}", award.about),
                None => award.about.clone(),
            })
            .into_any_element(),
            table.into_any_element(),
            div()
                .flex_none()
                .pt(px(12.0))
                .child(self.award_strip(award, cx))
                .into_any_element(),
        ];
        let list = column()
            .id("award totals")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pb(px(24.0))
            .children(content);
        column()
            .flex_1()
            .min_h_0()
            .child(self.scrolls("award totals", list, cx))
    }

    // Lists

    /// Which line of the totals, which lines of it, and what is looked for.
    fn award_choice_strips(
        &self,
        award: &Award,
        view: &View,
        part: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let row_name = self.row_named(award, view.base, &view.row).label;
        let picker = chip("award row", "", row_name != MIXED)
            .gap(px(6.0))
            .child(row_name)
            .child("\u{25be}")
            .on_click(Self::act(cx, |s| s.open_page(Page::AwardRows)));
        let counts = self.award_line_counts(award, view, part);
        let shown = counts.iter().map(|(choice, count)| {
            let choice = *choice;
            chip(choice, "", view.shown == choice)
                .gap(px(6.0))
                .child(plain(choice))
                .child(
                    div()
                        .opacity(0.75)
                        .text_size(px(14.0))
                        .child(count.to_string()),
                )
                .on_click(Self::act(cx, move |s| s.set_option(SHOWN, choice)))
        });
        let picker = (part != MATRIX).then_some(picker);
        let all: Vec<_> = picker.into_iter().chain(shown).collect();
        column()
            .flex_none()
            .child(strip("award shown", all))
            .child(self.typing_line("Search", FIND, "Name, band, callsign", cx))
    }

    fn award_things_phone(&self, award: &Award, cx: &mut Context<Self>) -> Div {
        let view = self.award_view();
        let list = self.award_things(award, &view);
        let empty = list
            .is_empty()
            .then(|| self.nothing_here().px(px(20.0)).py(px(12.0)));
        let entity = award.counts == Kind::Entity;
        let rows = Rows::of("award things", list.len());
        let handle = rows.scroll();
        let lines = uniform_list(
            "award things",
            list.len(),
            cx.processor(move |_: &mut Self, range: std::ops::Range<usize>, _, cx| {
                rows.lines(&list, range, |i, t| Self::thing_entry(i, t, entity, cx))
            }),
        )
        .track_scroll(&handle);
        let sort = self.award_sort_strip(
            &["Name", "Number", "State", "Contacts", "First", "Last"],
            view.sort,
            cx,
        );
        column()
            .flex_1()
            .min_h_0()
            .child(self.award_choice_strips(award, &view, LIST, cx))
            .child(sort)
            .children(empty)
            .child(lines.flex_1().min_h_0())
    }

    /// What a computer does with the names of the columns.
    fn award_sort_strip(
        &self,
        columns: &[&'static str],
        sort: Sort,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let chips = columns.iter().map(|name| {
            let (name, on) = (*name, sort.column == *name);
            let arrow = on.then_some(if sort.down { "\u{25be}" } else { "\u{25b4}" });
            chip(SharedString::from(format!("sort {name}")), "", on)
                .gap(px(5.0))
                .named(format!("Sort by {name}"))
                .child(name)
                .children(arrow)
                .on_click(Self::act(cx, move |s| s.sort_award(name)))
        });
        strip("award sort", chips.collect::<Vec<_>>())
    }

    fn thing_entry(
        index: usize,
        thing: &Thing,
        entity: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = match (thing.name.is_empty(), entity) {
            (true, _) => thing.key.clone(),
            (_, true) => thing.name.clone(),
            _ => format!("{} {}", thing.key, thing.name),
        };
        let mut about: Vec<String> = Vec::new();
        if entity {
            about.push(format!("{} {}", thing.prefix, thing.key).trim().into());
        }
        if !thing.bands.is_empty() {
            about.push(thing.bands.join(", "));
        }
        let key = thing.key.clone();
        entry(("award thing", index))
            .h(px(LINE))
            .child(two_lines(name, about.join("  ")))
            .child(
                div()
                    .flex_none()
                    .text_color(rgb(match thing.status {
                        Status::New => hue().text_dim,
                        _ => hue().text_soft,
                    }))
                    .child(plain_state(thing.state())),
            )
            .when(!thing.contacts.is_empty(), |d| {
                d.child(more(thing.contacts.len().to_string()))
                    .on_click(Self::act(cx, move |s| s.open_award_thing(&key)))
            })
            .into_any_element()
    }

    fn award_contacts_phone(&self, award: &Award, cx: &mut Context<Self>) -> Div {
        let view = self.award_view();
        let list = self.award_contacts(award, &view);
        let chosen = self.awards.look.chosen.clone();
        let count = list.iter().filter(|m| chosen.contains(&m.id)).count();
        let empty = list
            .is_empty()
            .then(|| self.nothing_here().px(px(20.0)).py(px(12.0)));
        let thing = view.thing.as_ref().map(|key| {
            let names = award.list.and_then(|l| self.names_of(l));
            let name = award.name_of(key, &self.countries(), names.as_deref());
            let name = if name.is_empty() { key.clone() } else { name };
            chip("one thing", "", true)
                .gap(px(6.0))
                .named(format!("Only {name}"))
                .child(name)
                .child(icon("close", 14.0, hue().selected_text))
                .on_click(Self::act(cx, |s| s.awards.look.thing = None))
        });
        let each = Self::entries(EACH).into_iter().map(|e| {
            chip(e, e, e == view.each).on_click(Self::act(cx, move |s| s.set_option(EACH, e)))
        });
        let each: Vec<_> = each.collect();
        let every = count > 0 && count == list.len();
        let all = chip("all contacts", "Choose all", every)
            .on_click(Self::act(cx, Self::choose_all_award_contacts));
        let each: Vec<_> = thing.into_iter().chain([all]).chain(each).collect();
        let sort = self.award_sort_strip(
            &["Date", "Callsign", "Band", "Mode", "Name", "State"],
            view.sort,
            cx,
        );
        let rows = Rows::of("award contacts", list.len());
        let handle = rows.scroll();
        let lines = uniform_list(
            "award contacts",
            list.len(),
            cx.processor(move |_: &mut Self, range: std::ops::Range<usize>, _, cx| {
                rows.lines(&list, range, |i, m| {
                    Self::made_entry(i, m, chosen.contains(&m.id), cx)
                })
            }),
        )
        .track_scroll(&handle);
        let deeds = self.editing.is_none().then(|| {
            div()
                .flex_none()
                .border_t_1()
                .border_color(rgb(hue().line))
                .child(self.award_deeds_phone(award, count, cx))
        });
        column()
            .flex_1()
            .min_h_0()
            .child(self.award_choice_strips(award, &view, CONTACTS, cx))
            .child(strip("award each", each))
            .child(sort)
            .children(empty)
            .child(lines.flex_1().min_h_0())
            .children(deeds)
    }

    fn made_entry(index: usize, made: &Made, chosen: bool, cx: &mut Context<Self>) -> AnyElement {
        let (id, same) = (made.id.clone(), made.id.clone());
        let color = if chosen {
            hue().selected
        } else {
            hue().text_faint
        };
        let name = match made.name.is_empty() {
            true => made.key.clone(),
            false => made.name.clone(),
        };
        let about = format!("{}  {}  {}  {name}", made.date(), made.band, made.mode);
        let tick = row()
            .id(("choose contact", index))
            .flex_none()
            .w(px(54.0))
            .h_full()
            .justify_center()
            .cursor_pointer()
            .pressed(chosen)
            .named(format!("Choose {}", crate::words::raw(&made.call)))
            .child(
                row()
                    .size(px(24.0))
                    .justify_center()
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(rgb(color))
                    .when(chosen, |d| {
                        d.bg(rgb(color))
                            .child(icon("check", 16.0, hue().selected_text))
                    }),
            )
            .on_click(Self::act(cx, move |s| s.choose_award_contact(&id)));
        row()
            .w_full()
            .h(px(LINE))
            .child(tick)
            .child(
                entry(("award contact", index))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .pl(px(0.0))
                    .child(
                        two_lines(crate::words::raw(&made.call), "")
                            .child(dim(about).truncate().text_size(px(14.0))),
                    )
                    .child(dim(plain_state(made.state())).flex_none())
                    .child(more(""))
                    .on_click(Self::act(cx, move |s| s.open_logged(&same))),
            )
            .into_any_element()
    }

    /// What can be done with the contacts that are ticked.
    fn award_deeds_phone(
        &self,
        award: &Award,
        count: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let deed = |id: &'static str, label: &'static str| {
            chip(id, label, false).when(count == 0, |d| d.opacity(0.55))
        };
        let mut all = Vec::new();
        if self.award_undo().is_some() {
            all.push(chip("undo marks", "Undo", false).on_click(Self::act(cx, Self::undo_marks)));
        }
        if has_credits(award) {
            all.push(
                deed("mark submitted", "Mark as applied for")
                    .on_click(Self::act(cx, |s| s.mark_chosen(Mark::Submitted))),
            );
            all.push(
                deed("mark granted", "Mark as granted")
                    .on_click(Self::act(cx, |s| s.mark_chosen(Mark::Granted))),
            );
            all.push(
                deed("mark nothing", "Take the mark back")
                    .on_click(Self::act(cx, |s| s.mark_chosen(Mark::Nothing))),
            );
        }
        all.push(
            deed("one contact", "Credits")
                .on_click(Self::act(cx, |s| s.open_page(Page::AwardCredits))),
        );
        all.push(
            deed("cards of award", "Ask for a confirmation")
                .on_click(Self::act(cx, Self::cards_of_chosen)),
        );
        all.push(deed("labels of award", "Labels").on_click(Self::label_chosen_now(cx)));
        all.push(
            deed("show in logbook", "Show in logbook")
                .on_click(Self::act(cx, Self::show_chosen_in_logbook)),
        );
        strip("award deeds", all)
    }

    // Matrix

    fn award_map_phone(&mut self, award: &Award, cx: &mut Context<Self>) -> Div {
        let map = self.award_globe(award, cx);
        let view = self.award_view();
        let (who, about) = self.award_map_words(award);
        let chosen = self.chosen_on_award_map(award);
        let line = entry("on the award map").child(two_lines(who, about));
        let line = match chosen {
            Some(key) => line
                .child(more("Contacts"))
                .on_click(Self::act(cx, move |s| s.open_award_thing(&key)))
                .into_any_element(),
            None => line.cursor_default().into_any_element(),
        };
        column()
            .flex_1()
            .min_h_0()
            .child(self.award_choice_strips(award, &view, MAP, cx))
            .child(
                row()
                    .flex_none()
                    .flex_wrap()
                    .px(px(20.0))
                    .py(px(8.0))
                    .gap(px(12.0))
                    .children(crate::award_map::map_legend()),
            )
            .child(map)
            .child(line)
    }

    pub(super) fn award_matrix_phone(&self, award: &Award, cx: &mut Context<Self>) -> Div {
        let view = self.award_view();
        let matrix = self.award_matrix(award, &view);
        let need = THINGS + matrix.columns.len() as f32 * (MARK + 4.0) + 8.0;
        let head = matrix.columns.iter().map(|c| {
            row()
                .flex_none()
                .w(px(MARK + 4.0))
                .justify_center()
                .whitespace_nowrap()
                .text_size(px(12.0))
                .child(match *c {
                    perfect_sdr_entity::SATELLITE => "Sat",
                    "Digital" => "Digi",
                    c => c,
                })
        });
        let head = row()
            .relative()
            .flex_none()
            .h(px(30.0))
            .text_color(rgb(hue().text_dim))
            .child(div().flex_none().w(px(THINGS)))
            .children(head)
            .child(self.stays_left(Wide::Matrix, THINGS, hue().background));
        let empty = matrix
            .lines
            .is_empty()
            .then(|| self.nothing_here().px(px(20.0)).py(px(12.0)));
        let count = matrix.lines.len();
        let rows = Rows::of("award matrix", count);
        let handle = rows.scroll();
        let lines = uniform_list(
            "award matrix",
            count,
            cx.processor(move |s: &mut Self, range: std::ops::Range<usize>, _, cx| {
                rows.lines(&matrix.lines, range, |i, line| {
                    s.matrix_entry(i, line, &matrix.columns, cx)
                })
            }),
        )
        .track_scroll(&handle);
        let table = column()
            .size_full()
            .child(head)
            .child(lines.flex_1().min_h_0());
        column()
            .flex_1()
            .min_h_0()
            .child(self.award_choice_strips(award, &view, MATRIX, cx))
            .child(
                row()
                    .flex_none()
                    .flex_wrap()
                    .px(px(20.0))
                    .py(px(8.0))
                    .gap(px(12.0))
                    .children(legend()),
            )
            .children(empty)
            .child(self.sideways(Wide::Matrix, need, table))
    }

    fn matrix_entry(
        &self,
        index: usize,
        line: &Line,
        columns: &[&'static str],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let words = match (line.name.is_empty(), line.key.parse::<u32>().is_ok()) {
            (true, _) => line.key.clone(),
            (_, true) => line.name.clone(),
            _ => format!("{} {}", line.key, line.name),
        };
        let cells = line.cells.iter().zip(columns).enumerate();
        let cells = cells.map(|(i, (stage, column))| {
            let (stage, column, key) = (*stage, *column, line.key.clone());
            row()
                .id(("column", i))
                .flex_none()
                .w(px(MARK + 4.0))
                .h_full()
                .justify_center()
                .when_some(stage, |d, stage| {
                    d.cursor_pointer()
                        .named(format!("{column}, {}", stage_words(stage)))
                        .on_click(Self::act(cx, move |s| s.open_award_cell(column, &key)))
                        .child(stage_mark(stage, MARK, 32.0))
                })
        });
        let cells: Vec<_> = cells.collect();
        let missing = line.cells.iter().all(Option::is_none);
        row()
            .id(("matrix line", index))
            .relative()
            .w_full()
            .h(px(42.0))
            .border_b_1()
            .border_color(rgb(hue().line))
            .when(missing, |d| d.text_color(rgb(hue().text_dim)))
            .child(div().flex_none().w(px(THINGS)))
            .children(cells)
            .child(
                self.stays_left(Wide::Matrix, THINGS, hue().background)
                    .pl(px(16.0))
                    .pr(px(6.0))
                    .text_size(px(15.0))
                    .child(div().truncate().child(words)),
            )
            .into_any_element()
    }

    // Pages

    /// The lines of the totals, to list another one.
    pub fn award_rows_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Bands and modes", None, cx);
        let Some(award) = self.open_award() else {
            return self.rolls("award rows", title, [], cx);
        };
        let view = self.award_view();
        let now = self.row_named(&award, view.base, &view.row).label;
        let rows = self.award_rows(&award, view.base);
        let lines = rows.iter().map(|r| {
            let label = r.label.clone();
            Self::tick_line(
                SharedString::from(format!("row {label}")),
                label.clone(),
                "",
                label == now,
            )
            .on_click(Self::act(cx, move |s| {
                s.look_at_row(&label);
                s.go_back();
            }))
            .into_any_element()
        });
        let lines: Vec<_> = lines.collect();
        self.rolls("award rows", title, lines, cx)
    }

    /// Files and prints of what is shown.
    pub fn award_files_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Save or print", None, cx);
        let of = format!("Saves the part that is open: {}", self.option(PART));
        let mut content = vec![
            remark(of).into_any_element(),
            entry("print award")
                .child(two_lines(
                    "Print",
                    "Pages for paper, with colors in the matrix",
                ))
                .child(more(""))
                .on_click(Self::print_award_now(cx))
                .into_any_element(),
        ];
        content.extend(Form::ALL.map(|form| {
            entry(form.label())
                .child(two_lines(form.label(), form.about()))
                .child(more(""))
                .on_click(Self::act(cx, move |s| s.save_award(form)))
                .into_any_element()
        }));
        self.rolls("award files", title, content, cx)
    }

    pub fn award_credits_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Credits", None, cx);
        let chosen = self.chosen_award_contacts();
        let content = match chosen.first() {
            Some(id) => {
                let words = self.contact_by_id(id).map(|c| {
                    remark(format!("{}, {}", crate::words::raw(&c.call), c.date)).into_any_element()
                });
                words
                    .into_iter()
                    .chain(self.credit_lines(id, cx))
                    .collect::<Vec<_>>()
            }
            None => vec![remark("Tick a contact first.").into_any_element()],
        };
        self.rolls("award credits", title, content, cx)
    }

    /// Which awards count a contact, to change by a touch. The page of a contact can have these lines too.
    pub fn credit_lines(&self, id: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (noted, others) = self.credits_found(id);
        let mut lines = vec![
            div()
                .flex_none()
                .px(px(20.0))
                .pt(px(12.0))
                .child(self.label("Submitted and granted", "Credits", cx))
                .into_any_element(),
            self.typing_line("Search", crate::award_marks::FIND, "Find an award", cx)
                .into_any_element(),
        ];
        for credit in noted.into_iter().chain(others) {
            let (id, name) = (id.to_string(), credit.name.clone());
            lines.push(
                entry(SharedString::from(format!("credit {name}")))
                    .child(div().flex_1().min_w_0().truncate().child(credit.label))
                    .child(match credit.mark {
                        Mark::Nothing => dim("None"),
                        mark => bold(mark.label()),
                    })
                    .on_click(Self::act(cx, move |s| s.next_mark(&id, &name)))
                    .into_any_element(),
            );
        }
        lines
    }

    /// Opens the page of a contact.
    pub fn open_logged(&mut self, id: &str) {
        if let Some(index) = self.contacts.iter().position(|c| c.id == id) {
            self.open_contact(index);
        }
    }
}
