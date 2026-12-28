// SPDX-License-Identifier: MPL-2.0

//! All countries on a phone, one of them, the callsigns that the person knows better, and the lists of users and members.

use gpui::{AnyElement, Context, SharedString, div, px, rgb, uniform_list};
use perfect_sdr_entity::{Proof, Roster, Status, day_words};

use super::Page;
use super::kit::*;
use crate::country_data::{
    CALL, CountryLine, FIND, FIND_OWN, FORM, ORDER, ORDERS, PARTS, RENEW, RENEWALS, SHOWN,
    SHOWN_CHOICES, wikipedia,
};
use crate::members::{PROOFS, TOKEN, WEEKLY, list_name};
use crate::reader::Rows;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

/// Height of a line of the list.
const LINE: f32 = 56.0;

impl Station {
    /// One of the pages of this file, by its place in [`PARTS`].
    pub fn open_countries(&mut self, part: usize) {
        self.open_page([Page::Countries, Page::SpecialCalls, Page::Members][part]);
    }

    pub fn countries_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        column()
            .flex_1()
            .min_h_0()
            .child(self.small_title("Countries", None, cx))
            .child(self.countries_phone(cx))
            .into_any_element()
    }

    /// The list of all countries without a title. It fills the place it is given.
    pub fn countries_phone(&self, cx: &mut Context<Self>) -> AnyElement {
        let lines = self.country_lines();
        let shown = SHOWN_CHOICES.iter().map(|c| {
            chip(
                SharedString::from(format!("countries {c}")),
                *c,
                self.option(SHOWN) == *c,
            )
            .on_click(Self::act(cx, move |s| s.set_option(SHOWN, c)))
        });
        let shown = strip("countries shown", shown.collect::<Vec<_>>());
        let orders = ORDERS.iter().map(|o| {
            chip(
                SharedString::from(format!("countries by {o}")),
                *o,
                self.option(ORDER) == *o,
            )
            .on_click(Self::act(cx, move |s| s.set_option(ORDER, o)))
        });
        let orders = strip("countries order", orders.collect::<Vec<_>>());
        let ways = segments([
            chip("special callsigns", PARTS[1], false)
                .on_click(Self::act(cx, |s| s.open_page(Page::SpecialCalls))),
            chip("members", PARTS[2], false)
                .on_click(Self::act(cx, |s| s.open_page(Page::Members))),
        ]);
        let count = lines.len();
        let words = match count {
            1 => "1 country".to_string(),
            count => format!("{count} countries"),
        };
        let list = Rows::of("country lines", count);
        let handle = list.scroll();
        let rows = uniform_list(
            "country lines",
            count,
            cx.processor(move |_: &mut Self, range: std::ops::Range<usize>, _, cx| {
                list.lines(&lines, range, |i, line| Self::country_entry(i, line, cx))
            }),
        )
        .track_scroll(&handle);
        column()
            .flex_1()
            .min_h_0()
            .child(ways)
            .child(self.typing_line("Find", FIND, "Name, prefix, number or callsign", cx))
            .child(shown)
            .child(orders)
            .child(
                row()
                    .flex_none()
                    .px(px(SIDES))
                    .child(dim(words).flex_1())
                    .children(self.info(SHOWN, cx)),
            )
            .child(rows.flex_1().min_h_0())
            .into_any_element()
    }

    fn country_entry(index: usize, line: &CountryLine, cx: &mut Context<Self>) -> AnyElement {
        let e = &line.entity;
        let number = e.number;
        let mut about = vec![
            e.prefix.clone(),
            e.number.to_string(),
            format!("CQ {}", e.cq),
            format!("ITU {}", e.itu),
            e.continent.clone(),
        ];
        about.extend(e.end.map(|d| format!("until {}", day_words(d))));
        entry(("country line", index))
            .h(px(LINE))
            .overflow_hidden()
            .child(two_lines(e.name.clone(), about.join(", ")))
            .child(
                div()
                    .flex_none()
                    .text_color(rgb(match line.marks.ever {
                        Status::New => hue().text_dim,
                        _ => hue().text_soft,
                    }))
                    .child(match (line.marks.ever, line.deleted) {
                        (Status::New, true) => "Deleted",
                        (Status::New, false) => "",
                        (status, _) => status.label(),
                    }),
            )
            .on_click(Self::act(cx, move |s| {
                s.awards.country_data.open = Some(number);
                s.open_page(Page::Country);
            }))
            .into_any_element()
    }

    /// Everything about one country.
    pub fn country_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(line) = self.open_country() else {
            return self.countries_page(cx);
        };
        let url = wikipedia(&line.entity.name);
        let button = chip("wikipedia", "Wikipedia", false)
            .mr(px(12.0))
            .on_click(Self::act(cx, move |s| s.shared.open = Some(url.clone())));
        let title = self.small_title("Country", Some(button), cx);
        let mut content = vec![
            bold(line.entity.name.clone())
                .flex_none()
                .px(px(SIDES))
                .py(px(8.0))
                .text_size(px(20.0))
                .into_any_element(),
        ];
        content.push(
            div()
                .px(px(SIDES))
                .pb(px(8.0))
                .child(self.place_buttons(line.entity.number, cx))
                .into_any_element(),
        );
        let facts = self.about_country(&line);
        content.extend(facts.into_iter().map(|(name, value)| {
            row()
                .flex_none()
                .px(px(SIDES))
                .py(px(5.0))
                .gap(px(12.0))
                .child(dim(name).flex_1())
                .child(value)
                .into_any_element()
        }));
        let on = |wanted: Status| {
            let bands = line.bands.iter().filter(move |b| b.1 == wanted);
            bands.map(|b| b.0).collect::<Vec<_>>().join(", ")
        };
        for (name, status) in [
            ("Confirmed on", Status::Confirmed),
            ("Worked on", Status::Worked),
        ] {
            if !on(status).is_empty() {
                content.push(caption(name).into_any_element());
                content.push(remark(on(status)).into_any_element());
            }
        }
        if !line.prefixes.is_empty() {
            content.push(caption("Prefixes").into_any_element());
            content.push(remark(crate::words::raw(&line.prefixes)).into_any_element());
        }
        self.rolls("country", title, content, cx)
    }

    /// The callsigns that the person knows better.
    pub fn special_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let add = chip("add special", "Add", false)
            .mr(px(12.0))
            .on_click(Self::act(cx, |s| {
                s.clear_special();
                s.open_page(Page::SpecialCall);
            }));
        let title = self.small_title("Special callsigns", Some(add), cx);
        let calls = self.special_calls();
        let mut content = vec![
            row()
                .flex_none()
                .px(px(SIDES))
                .py(px(8.0))
                .child(self.label(self.special_words(), CALL, cx))
                .into_any_element(),
            self.typing_line("Find", FIND_OWN, "Callsign or country", cx)
                .into_any_element(),
        ];
        if calls.is_empty() {
            content.push(
                remark("Add a callsign that is somewhere else than its letters say.")
                    .into_any_element(),
            );
        }
        for (at, e) in &calls {
            let at = *at;
            let words = match e.active {
                true => self.special_about(e),
                false => format!("Off, {}", self.special_about(e)),
            };
            content.push(
                entry(("special", at))
                    .child(two_lines(e.call.clone(), words))
                    .child(more(""))
                    .on_click(Self::act(cx, move |s| {
                        s.change_special(at);
                        s.open_page(Page::SpecialCall);
                    }))
                    .into_any_element(),
            );
        }
        let all_on = calls.iter().all(|c| c.1.active);
        let mut deeds = Vec::new();
        if !calls.is_empty() {
            let label = if all_on { "All off" } else { "All on" };
            deeds.push(
                chip("every special", label, false).on_click(Self::act(cx, move |s| {
                    let done = s.activate_special(None, !all_on);
                    s.or_say(done);
                })),
            );
        }
        if self.can_undo_special() {
            deeds.push(
                chip("undo special", "Undo", false).on_click(Self::act(cx, Self::undo_special)),
            );
        }
        deeds.push(
            chip("read special", "Read the file again", false)
                .on_click(Self::act(cx, Self::read_special_again)),
        );
        content.push(strip("special deeds", deeds).into_any_element());
        self.rolls("special callsigns", title, content, cx)
    }

    /// The form for one of them.
    pub fn special_form(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Special callsign", None, cx);
        let changing = self.awards.country_data.changing;
        let mut content: Vec<AnyElement> = FORM
            .iter()
            .map(|&(name, label, empty)| {
                self.typing_line(label, name, empty, cx)
                    .children(self.info(name, cx))
                    .into_any_element()
            })
            .collect();
        if let Some(at) = changing {
            let on = self.countries().own().get(at).is_some_and(|e| e.active);
            content.push(
                Self::tick_line("special on", "Counts", "", on)
                    .on_click(Self::act(cx, move |s| {
                        let done = s.activate_special(Some(at), !on);
                        s.or_say(done);
                    }))
                    .into_any_element(),
            );
        }
        let page = self.rolls("special callsign", title, content, cx);
        let save = large_button("save special", "Save", true).on_click(Self::act(cx, |s| {
            s.save_special();
            // What was not good stays to be corrected.
            if s.text(CALL).is_empty() {
                s.go_back();
            }
        }));
        let delete = changing.map(|at| {
            large_button("delete special", "Delete", false).on_click(Self::act(cx, move |s| {
                let done = s.delete_special(at);
                s.or_say(done);
                s.go_back();
            }))
        });
        self.with_foot(page, delete.into_iter().chain([save]), cx)
    }

    /// The country file, the lists of users and members, and what confirms a contact.
    pub fn members_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Lists", None, cx);
        let mut content = vec![
            entry("renew countries")
                .child(two_lines("Country file", self.country_file_words()))
                .child(more("Load the newest"))
                .on_click(Self::act(cx, Self::renew_countries))
                .into_any_element(),
        ];
        content.extend(self.former_country_file().map(|words| {
            entry("use former")
                .child(two_lines("The one before", words))
                .child(more("Use the one before"))
                .on_click(Self::act(cx, Self::use_former_countries))
                .into_any_element()
        }));
        content.push(
            row()
                .flex_none()
                .px(px(SIDES))
                .pt(px(12.0))
                .child(self.label("Renew by itself", RENEW, cx))
                .into_any_element(),
        );
        let often = RENEWALS.iter().map(|r| {
            chip(
                SharedString::from(format!("renew {r}")),
                *r,
                self.option(RENEW) == *r,
            )
            .on_click(Self::act(cx, move |s| s.set_option(RENEW, r)))
        });
        content.push(strip("renew by itself", often.collect::<Vec<_>>()).into_any_element());
        content.push(
            row()
                .flex_none()
                .px(px(SIDES))
                .pt(px(16.0))
                .child(self.label("Users and members", "Users and members", cx))
                .into_any_element(),
        );
        for roster in Roster::ALL {
            let id = SharedString::from(format!("load {}", roster.label()));
            content.push(
                entry(id)
                    .child(two_lines(list_name(roster), self.roll_words(roster)))
                    .child(more("Update now"))
                    .on_click(Self::act(cx, move |s| s.renew_roll(roster)))
                    .into_any_element(),
            );
            let weekly = WEEKLY.iter().find(|w| w.0 == roster);
            content.extend(weekly.map(|w| self.switch_line(w.1, w.1, cx)));
        }
        content.push(
            self.typing_line(TOKEN, TOKEN, "From the settings of Club Log", cx)
                .children(self.info(TOKEN, cx))
                .into_any_element(),
        );
        content.push(
            row()
                .flex_none()
                .px(px(SIDES))
                .pt(px(16.0))
                .child(self.label("Confirmed by", PROOFS, cx))
                .into_any_element(),
        );
        let proofs = self.proofs();
        content.extend(Proof::ALL.map(|proof| {
            let label = match proof {
                Proof::Card => "Paper card",
                other => other.label(),
            };
            let id = SharedString::from(format!("proof {}", proof.label()));
            Self::tick_line(id, label, "", proofs.has(proof))
                .on_click(Self::act(cx, move |s| s.toggle_proof(proof)))
                .into_any_element()
        }));
        self.rolls("members", title, content, cx)
    }
}
