// SPDX-License-Identifier: MPL-2.0

//! The awards with what the logbook has of them, and who is behind a callsign. The parts of one award are in
//! `award_parts.rs`, own awards in `own_awards.rs`.

use gpui::{AnyElement, Context, Div, Stateful, div, px, relative, rgb};
use perfect_sdr_entity::{Award, Kind, List, Proof};

use super::*;
use crate::award_grid::thin_bar;
use crate::awards::{BAND, COUNTRIES, DAYS, DELETED, MODE, OWN, PROOFS, VIEW, day_of};
use crate::lookup::FIND;
use crate::words::prelude::*;

impl Station {
    pub(super) fn awards_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let upright = self.is_upright();
        let roomy = self.window.0 >= wide(1400.0);
        let view = self.option(VIEW);
        let views = Self::entries(VIEW).into_iter().map(|v| (v, v));
        let views = Self::segments(VIEW, views, Some(view), cx, |s, v| {
            s.close_lookup();
            s.set_option(VIEW, v);
        });
        let filters = (view != OWN).then(|| self.award_filters(cx));
        let head = self
            .head(roomy.then_some("Awards"), cx)
            .child(views)
            .children(filters.filter(|_| !upright))
            .child(div().flex_1())
            .child(self.search_field(FIND, "Look up a callsign", 230.0, cx));
        let below = upright.then(|| {
            let filters = (view != OWN).then(|| self.award_filters(cx));
            row()
                .flex_none()
                .px(px(tight(14.0)))
                .pb(px(tight(10.0)))
                .children(filters)
        });
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)));
        let split = |list: Div, beside: Div, body: Div| match upright {
            true => body
                .flex_col()
                .child(list.flex_none().h(relative(0.3)))
                .child(beside.flex_1()),
            false => body
                .child(list.flex_none().w(px(wide(330.0))))
                .child(beside.flex_1().min_w_0()),
        };
        let body = match (self.lookup.shown.clone(), view) {
            (Some(call), _) => split(self.awards_list(cx), self.person_card(&call, cx), body),
            (_, COUNTRIES) => body.child(self.countries_view(cx).flex_1().min_w_0()),
            (_, OWN) => split(self.own_awards_list(cx), self.own_award_card(cx), body),
            _ => split(self.awards_list(cx), self.award_card(cx), body),
        };
        [head.into_any_element()]
            .into_iter()
            .chain(below.map(IntoElement::into_any_element))
            .chain([body.into_any_element()])
            .collect()
    }

    /// The place of the table of all countries. `countries_card` of `countries.rs` goes in here.
    fn countries_view(&self, cx: &mut Context<Self>) -> Div {
        match self.award("dxcc") {
            Some(award) => card()
                .min_h_0()
                .child(headline(award.name.clone()).flex_none())
                .child(self.award_matrix_part(&award, cx)),
            None => card().child(dim("Nothing here.")),
        }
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
        let caret = editing && (self.ticks / 22).is_multiple_of(2);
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
                true => dim(words),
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
        let country_file = row()
            .flex_none()
            .pt(px(tight(8.0)))
            .px(px(tight(10.0)))
            .gap(px(tight(8.0)))
            .border_t_1()
            .border_color(rgb(hue().line))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(small()))
                    .child(self.label("Country file", "Country file", cx))
                    .child(dim(self.country_file_words()).truncate()),
            )
            .child(
                chip("newest country file", "Load the newest", false)
                    .on_click(Self::act(cx, Self::renew_countries)),
            );
        card()
            .min_h_0()
            .p(px(tight(8.0)))
            .child(self.scrolls("awards", list, cx))
            .child(country_file)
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
            .child(headline(award.name.clone()).min_w_0().truncate())
            .children(self.year_of_award(&award).map(|y| dim(y).flex_none()))
            .children(tally.is_done(&award).then(|| dim("Reached").flex_none()))
            .child(div().flex_1())
            .children(award.list.map(|list| self.names_button(list, cx)))
            .children((!rules.is_empty()).then(|| {
                chip("rules", "Rules", false).on_click(Self::act(cx, move |s| s.open_rules(&rules)))
            }))
            .children(self.info("Award", cx));
        card()
            .min_h_0()
            .child(title)
            .child(dim(award.about.clone()).flex_none())
            .child(self.award_parts_bar(cx))
            .child(self.award_proofs_bar(&award, cx))
            .child(self.award_part_shown(&award, cx))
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
