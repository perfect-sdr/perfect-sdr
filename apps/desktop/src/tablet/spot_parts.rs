// SPDX-License-Identifier: MPL-2.0

//! What is on the sheets around the list of DX spots, and on the pages of a phone: the own filters, the look of the
//! list, earlier spots, and spots of one's own. Both have the same content, made of their own pieces.

use gpui::{AnyElement, Context, Div, SharedString, Stateful, div, px, rgb};
use perfect_sdr_cluster::{
    BANDS, Kind, Level, Member, Members, Program, Source, Spot, Thing, Wants,
};
use perfect_sdr_entity::Status;

use super::*;
use crate::cluster::deeds::{Deed, PARK_COMMENT, QSX, SpotFile};
use crate::cluster::filters::{self, Side, flip};
use crate::cluster::list::{COLORED, CONTINENTS, SIZE, STRIPES, ZERO};
use crate::cluster::standing::{ASKED, MARKED};
use crate::cluster::{AGES, CALL, COMMENT, SET, age};
use crate::phone::kit;
use crate::screen::mhz;
use crate::words::prelude::*;
use crate::words::t;

type Parts = Vec<AnyElement>;

/// Which part of a filter a row of chips is about.
fn id(what: &str, name: &str) -> SharedString {
    format!("{what} {name}").into()
}

fn choice(id: SharedString, label: impl Into<SharedString>, on: impl Into<Lit>) -> Stateful<Div> {
    match phone() {
        true => kit::chip(id, label, on),
        false => chip(id, label, on),
    }
}

fn choices(chips: impl IntoIterator<Item = Stateful<Div>>) -> AnyElement {
    match phone() {
        true => wrap(chips)
            .flex_none()
            .px(px(kit::SIDES))
            .py(px(5.0))
            .into_any_element(),
        false => wrap(chips).flex_none().into_any_element(),
    }
}

fn heading(text: impl Into<SharedString>) -> AnyElement {
    match phone() {
        true => kit::caption(text).into_any_element(),
        false => above(text).into_any_element(),
    }
}

fn words(text: impl Into<SharedString>) -> AnyElement {
    match phone() {
        true => kit::remark(text).into_any_element(),
        false => dim(text).flex_none().into_any_element(),
    }
}

fn list_line(id: SharedString) -> Stateful<Div> {
    match phone() {
        true => kit::entry(id),
        false => line().id(id).cursor_pointer(),
    }
}

fn both_lines(name: impl Into<SharedString>, about: impl Into<SharedString>) -> Div {
    match phone() {
        true => kit::two_lines(name, about),
        false => two_lines(name, about),
    }
}

/// A small button with a picture in a line of a list.
fn small_button(
    id: SharedString,
    picture: &'static str,
    name: impl Into<SharedString>,
) -> Stateful<Div> {
    choice(id, "", false)
        .w(px(sized(36.0, 30.0)))
        .h(px(sized(36.0, 30.0)))
        .px(px(0.0))
        .gap(px(0.0))
        .child(icon(picture, wide(16.0), hue().text))
        .named(name)
}

/// Whether something was never worked, was worked or is confirmed: ever, on the band and in the mode.
pub(super) fn three_marks(marks: Option<[Status; 3]>) -> Div {
    let Some(marks) = marks else {
        return div();
    };
    let said = ["Ever", "Band", "Mode"].into_iter().zip(marks);
    let said = said.map(|(level, s)| format!("{}: {}", t(level), t(s.label())));
    let said: Vec<_> = said.collect();
    let marks = ["E", "B", "M"]
        .into_iter()
        .zip(marks)
        .map(|(letter, status)| {
            row()
                .flex_none()
                .justify_center()
                .size(px(wide(19.0)))
                .rounded(px(5.0))
                .text_size(px(letters(11.0)))
                .line_height(px(wide(14.0)))
                .map(|d| match status {
                    Status::New => d
                        .bg(rgb(hue().wanted))
                        .text_color(rgb(hue().panel))
                        .font_weight(BOLD),
                    Status::Worked => d
                        .border_1()
                        .border_color(rgb(hue().text_dim))
                        .text_color(rgb(hue().text_soft)),
                    Status::Confirmed => d.text_color(rgb(hue().text_faint)),
                })
                .child(letter)
        });
    let marks: Vec<_> = marks.collect();
    div().child(
        row()
            .id("marks")
            .gap(px(3.0))
            .named(raw(said.join(", ")))
            .children(marks),
    )
}

impl Station {
    fn spot_field(
        &self,
        label: &'static str,
        name: &'static str,
        empty: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match phone() {
            true => self.typing_line(label, name, empty, cx).into_any_element(),
            false => self.named_field(label, name, empty, cx).into_any_element(),
        }
    }

    fn spot_switch(
        &self,
        label: &'static str,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match phone() {
            true => self.switch_line(label, key, cx),
            false => self.switch_row(label, key, cx).into_any_element(),
        }
    }

    fn spot_option(
        &self,
        label: &'static str,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match phone() {
            true => self.option_line(label, key, cx),
            false => line()
                .child(self.label(label, key, cx).flex_1())
                .child(self.option_segments(key, cx))
                .into_any_element(),
        }
    }

    pub(super) fn spot_sheet(&self, sheet: Sheet, cx: &mut Context<Self>) -> Div {
        let (title, content) = match sheet {
            Sheet::SpotFilters => ("Own filters", self.filters_part(cx)),
            Sheet::SpotColumns => ("Look of the list", self.spot_columns_part(cx)),
            Sheet::EarlierSpots => ("Earlier spots", self.earlier_spots_part(cx)),
            _ => ("Spot in the park", self.park_part(cx)),
        };
        column().child(self.sheet_head(title, cx)).children(content)
    }

    // The look of the list

    pub fn spot_columns_part(&self, cx: &mut Context<Self>) -> Parts {
        let shown = self.spot_columns();
        let on_phone = phone();
        let mut parts = Vec::new();
        parts.push(words(match on_phone {
            true => "This stands below the callsign, in this order.",
            false => {
                "Drag the edges in the head of the list for the widths, press a name there to sort."
            }
        }));
        for &(column, width) in &shown {
            let name = column.name();
            let button = |what: &'static str,
                          picture,
                          cx: &mut Context<Self>,
                          run: fn(&mut Self, _, f32)| {
                small_button(
                    id(what, name),
                    picture,
                    raw(format!("{}: {}", t(name), t(what))),
                )
                .on_click(Self::act(cx, move |s| run(s, column, width)))
            };
            let line = list_line(id("column", name))
                .cursor_default()
                .child(div().flex_1().min_w_0().truncate().child(name));
            let line = line.when(!on_phone, |d| {
                d.child(button("Narrower", "before", cx, |s, c, w| {
                    s.set_column_width(c, w - 10.0)
                }))
                .child(button("Wider", "after", cx, |s, c, w| {
                    s.set_column_width(c, w + 10.0)
                }))
            });
            parts.push(
                line.child(button("Further up", "up", cx, |s, c, _| {
                    s.move_spot_column(c, true)
                }))
                .child(button("Further down", "down", cx, |s, c, _| {
                    s.move_spot_column(c, false)
                }))
                .child(button("Take away", "cross", cx, |s, c, _| {
                    s.remove_column(c)
                }))
                .into_any_element(),
            );
        }
        let others = self.other_columns();
        if !others.is_empty() {
            parts.push(heading("Add"));
            parts.push(choices(others.into_iter().map(|c| {
                choice(id("add", c.name()), c.name(), false)
                    .on_click(Self::act(cx, move |s| s.add_column(c)))
            })));
        }
        parts.push(heading("All columns"));
        let usual = choice("usual columns".into(), "As at first", false)
            .on_click(Self::act(cx, Self::usual_columns));
        let fit = choice("fit columns".into(), "Fit widths", false)
            .on_click(Self::act(cx, Self::fit_columns));
        parts.push(choices(
            std::iter::once(usual).chain((!on_phone).then_some(fit)),
        ));
        if on_phone {
            parts.push(heading("Sorted by"));
            let (sorted, down) = self.spot_order();
            let all = crate::cluster::list::sortable();
            parts.push(choices(all.map(|c| {
                let on = c == sorted;
                let name = match on && down {
                    true => format!("{}, the other way", t(c.name())),
                    false => t(c.name()).to_string(),
                };
                choice(id("sort by", c.name()), raw(name), on)
                    .on_click(Self::act(cx, move |s| s.sort_spots_by(c)))
            })));
        }
        parts.push(heading("Letters and colors"));
        parts.push(self.spot_option("Text size", SIZE, cx));
        parts.push(self.spot_option("Distance", crate::units::DISTANCES, cx));
        parts.push(self.spot_switch(ZERO, ZERO, cx));
        if !on_phone {
            parts.push(self.spot_switch(STRIPES, STRIPES, cx));
        }
        parts.push(self.spot_switch(COLORED, COLORED, cx));
        parts
    }

    // Own filters

    pub fn filters_part(&self, cx: &mut Context<Self>) -> Parts {
        match self.cluster.list.own.draft.is_some() {
            true => self.draft_part(cx),
            false => self.filter_list(cx),
        }
    }

    fn filter_list(&self, cx: &mut Context<Self>) -> Parts {
        let count = self.cluster.kept.filters.len();
        let titles = self.own_filters();
        let mut parts = vec![choices([
            choice("new filter".into(), "New filter", MAIN)
                .on_click(Self::act(cx, |s| s.begin_filter(None))),
            choice("load filters".into(), "Load from file", false)
                .on_click(Self::act(cx, |s| s.wish_spot_file(SpotFile::LoadFilters))),
            choice("save filters".into(), "Save as file", false)
                .on_click(Self::act(cx, |s| s.wish_spot_file(SpotFile::SaveFilters))),
        ])];
        if count > 5 {
            parts.push(self.spot_field("Find", filters::FIND, "Name", cx));
        }
        if count == 0 {
            parts.push(words(
                "You have no filter of your own yet. A new one can have bands, modes, countries and much more.",
            ));
        } else if titles.is_empty() {
            parts.push(words("No filter has this name."));
        }
        let used = self.option(SET);
        for title in titles {
            let on = used == title;
            let button =
                |what: &'static str, picture, cx: &mut Context<Self>, run: fn(&mut Self, &str)| {
                    let title = title.clone();
                    small_button(
                        id(what, &title),
                        picture,
                        raw(format!("{title}: {}", t(what))),
                    )
                    .on_click(Self::act(cx, move |s| run(s, &title)))
                };
            let sure = self.cluster.list.own.sure.as_ref() == Some(&title);
            let delete = match sure {
                true => {
                    let title = title.clone();
                    choice(id("sure", &title), "Delete it", MAIN)
                        .on_click(Self::act(cx, move |s| s.press_delete_filter(&title)))
                }
                false => button("Delete", "trash", cx, Self::press_delete_filter),
            };
            let chosen = title.clone();
            let name = both_lines(raw(&title), raw(self.filter_words(&title)));
            parts.push(
                list_line(id("filter", &title))
                    .pressed(on)
                    .when(on, |d| {
                        d.child(icon("check", wide(17.0), hue().text_strong))
                    })
                    .child(name)
                    .child(button("Change", "edit", cx, |s, t| s.begin_filter(Some(t))))
                    .child(button("Copy", "copy", cx, Self::copy_filter))
                    .child(button("Further up", "up", cx, |s, t| {
                        s.move_filter(t, true)
                    }))
                    .child(button("Further down", "down", cx, |s, t| {
                        s.move_filter(t, false)
                    }))
                    .child(delete)
                    .on_click(Self::act(cx, move |s| {
                        // A second press lets everybody through again.
                        let next = if s.option(SET) == chosen {
                            "All"
                        } else {
                            &chosen
                        };
                        s.use_spot_filter(next)
                    }))
                    .into_any_element(),
            );
        }
        parts
    }

    fn draft_part(&self, cx: &mut Context<Self>) -> Parts {
        let Some(draft) = &self.cluster.list.own.draft else {
            return Vec::new();
        };
        let f = &draft.filter;
        let mut parts = vec![
            self.spot_field("Name", filters::TITLE, "My filter", cx),
            heading("Bands"),
        ];
        let flips = |what: &str,
                     name: &'static str,
                     on: bool,
                     cx: &mut Context<Self>,
                     run: Box<dyn Fn(&mut Self)>| {
            choice(id(what, name), name, on).on_click(Self::act(cx, move |s| run(s)))
        };
        let bands = BANDS.iter().enumerate().map(|(i, band)| {
            let run = Box::new(move |s: &mut Self| s.draft(|f| flip(&mut f.bands, i)));
            flips("band", band.name, f.bands.contains(&i), cx, run)
        });
        parts.push(choices(bands.collect::<Vec<_>>()));
        parts.push(self.spot_field("From, MHz", filters::FROM, "14.0", cx));
        parts.push(self.spot_field("To, MHz", filters::TO, "14.35", cx));
        parts.push(heading("Modes"));
        let kinds = Kind::ALL.map(|kind| {
            let run = Box::new(move |s: &mut Self| s.draft(|f| flip(&mut f.kinds, kind)));
            flips("mode", kind.label(), f.kinds.contains(&kind), cx, run)
        });
        parts.push(choices(kinds));
        parts.push(heading("Activity"));
        let programs = Program::ALL.map(|program| {
            let run = Box::new(move |s: &mut Self| s.draft(|f| flip(&mut f.programs, program)));
            let on = f.programs.contains(&program);
            flips("activity", program.label(), on, cx, run)
        });
        parts.push(choices(programs));

        parts.push(heading("New for the logbook"));
        let wants = self.wants_grid("filter wants", f.wants, &ASKED, cx, |s, wants| {
            s.draft(|f| f.wants = wants)
        });
        parts.push(wants);
        let run = Box::new(|s: &mut Self| s.draft(|f| f.not_worked_here ^= true));
        parts.push(choices([flips(
            "log",
            "Not in the log on this band and mode",
            f.not_worked_here,
            cx,
            run,
        )]));
        parts.push(heading("Member of"));
        let members = Member::ALL.map(|member| {
            let on = f.members.has(member);
            let change = move |m: &mut Members| m.set(member, !on);
            let run = Box::new(move |s: &mut Self| s.draft(|f| change(&mut f.members)));
            flips("member", member.label(), on, cx, run)
        });
        parts.push(choices(members));
        let missing = self.lists_not_here();
        if !missing.is_empty() {
            let text = format!("Not on this device yet: {}", missing.join(", "));
            parts.push(dim(text).into_any_element());
            let load = button("load lists", "Load the lists of members", false);
            let load = load.on_click(Self::act(cx, Self::load_missing_lists));
            parts.push(row().child(load).into_any_element());
        }

        parts.push(heading("Where the station is"));
        parts.push(self.continent_chips("there", &f.continents, cx, |f| &mut f.continents));
        parts.push(self.chosen_countries("in", &f.countries, cx, |f| &mut f.countries));
        parts.push(heading("Where it was heard"));
        parts.push(self.continent_chips("heard", &f.by_continents, cx, |f| &mut f.by_continents));
        parts.push(self.chosen_countries("heard in", &f.by_countries, cx, |f| &mut f.by_countries));
        parts.push(self.spot_field("Heard in CQ zones", filters::ZONES, "14, 15", cx));
        parts.push(heading("Add a country"));
        let side = draft.side;
        parts.push(choices(
            [(Side::There, "Station"), (Side::Heard, "Heard in")].map(|(one, name)| {
                choice(id("side", name), name, side == one).on_click(Self::act(cx, move |s| {
                    if let Some(draft) = &mut s.cluster.list.own.draft {
                        draft.side = one;
                    }
                }))
            }),
        ));
        parts.push(self.spot_field("Find a country", filters::COUNTRY, "Name or prefix", cx));
        let found = self.countries_found().into_iter().map(|(prefix, name)| {
            let label = raw(format!("{} ({prefix})", t(name)));
            choice(id("country", &prefix), label, false).on_click(Self::act(cx, move |s| {
                let prefix = prefix.clone();
                s.draft(|f| {
                    let list = match side {
                        Side::There => &mut f.countries,
                        Side::Heard => &mut f.by_countries,
                    };
                    if !list.contains(&prefix) {
                        list.push(prefix);
                    }
                });
                s.texts.insert(filters::COUNTRY, String::new());
            }))
        });
        parts.push(choices(found.collect::<Vec<_>>()));

        parts.push(heading("Callsigns and words"));
        parts.push(self.spot_field("Callsigns", filters::PATTERN, "Q1*, /^Q[1-3]/", cx));
        if let Some(problem) = self.pattern_problem() {
            let red = div()
                .flex_none()
                .when(phone(), |d| d.px(px(kit::SIDES)))
                .text_color(rgb(hue().transmit_text))
                .child(problem);
            parts.push(red.into_any_element());
        }
        parts.push(self.spot_field("Left out callsigns", filters::WITHOUT, "Q2XYZ", cx));
        parts.push(self.spot_field(
            "Text anywhere",
            filters::TEXT,
            "Callsign, country, park",
            cx,
        ));
        parts.push(self.spot_field("Words in the comment", filters::WORDS, "up, QSL via", cx));

        parts.push(heading("Sources"));
        let sources = Source::ALL.map(|source| {
            let run = Box::new(move |s: &mut Self| s.draft(|f| flip(&mut f.sources, source)));
            let on = f.sources.contains(&source);
            flips("source", source.label(), on, cx, run)
        });
        parts.push(choices(sources));
        parts.push(heading("Not older than"));
        let any = [("Any age", None)].into_iter();
        let ages = any.chain(AGES.map(|(name, age)| (name, Some(age))));
        let ages = ages.map(|(name, age)| {
            let run = Box::new(move |s: &mut Self| s.draft(|f| f.age = age));
            flips("age", name, f.age == age, cx, run)
        });
        parts.push(choices(ages.collect::<Vec<_>>()));
        parts.push(self.spot_field("Most entries", filters::MOST, "All", cx));
        let run = Box::new(|s: &mut Self| s.draft(|f| f.no_doubtful ^= true));
        parts.push(choices([flips(
            "doubtful",
            "No doubtful spots",
            f.no_doubtful,
            cx,
            run,
        )]));
        parts.push(heading(""));
        parts.push(choices([
            choice("save filter".into(), "Save filter", MAIN).on_click(Self::act(cx, |s| {
                let done = s.save_filter();
                s.or_say(done);
            })),
            choice("leave filter".into(), "Cancel", false)
                .on_click(Self::act(cx, Self::leave_filter)),
        ]));
        parts
    }

    fn continent_chips(
        &self,
        what: &'static str,
        chosen: &[String],
        cx: &mut Context<Self>,
        list: fn(&mut perfect_sdr_cluster::Filter) -> &mut Vec<String>,
    ) -> AnyElement {
        choices(CONTINENTS.map(|(name, short)| {
            let on = chosen.iter().any(|c| c.eq_ignore_ascii_case(short));
            choice(id(what, name), name, on).on_click(Self::act(cx, move |s| {
                s.draft(|f| flip(list(f), short.to_string()))
            }))
        }))
    }

    /// A press takes one away.
    fn chosen_countries(
        &self,
        what: &'static str,
        chosen: &[String],
        cx: &mut Context<Self>,
        list: fn(&mut perfect_sdr_cluster::Filter) -> &mut Vec<String>,
    ) -> AnyElement {
        let chips = chosen.iter().cloned().map(|prefix| {
            let name = t(self.country_behind(&prefix));
            choice(id(what, &prefix), "", true)
                .gap(px(6.0))
                .child(raw(name))
                .child(icon("cross", 11.0, hue().selected_text))
                .on_click(Self::act(cx, move |s| {
                    s.draft(|f| list(f).retain(|p| *p != prefix))
                }))
        });
        choices(chips.collect::<Vec<_>>())
    }

    /// What has to be new: ever, on the band or in the mode.
    pub fn wants_grid(
        &self,
        what: &'static str,
        wants: Wants,
        things: &[Thing],
        cx: &mut Context<Self>,
        change: fn(&mut Self, Wants),
    ) -> AnyElement {
        let lines = things.iter().map(|&thing| {
            let levels = [
                (Level::Ever, "Ever"),
                (Level::Band, "Band"),
                (Level::Mode, "Mode"),
            ];
            let chips = levels.map(|(level, name)| {
                let on = wants.has(thing, level);
                let mut next = wants;
                next.set(thing, level, !on);
                choice(id(thing.label(), name), name, on)
                    .h(px(sized(36.0, 28.0)))
                    .px(px(tight(9.0)))
                    .text_size(px(small()))
                    .named(raw(format!("{}: {}", t(thing.label()), t(name))))
                    .on_click(Self::act(cx, move |s| change(s, next)))
            });
            row()
                .gap(px(tight(5.0)))
                .child(div().flex_1().min_w_0().truncate().child(thing.label()))
                .children(chips)
        });
        let lines: Vec<_> = lines.collect();
        column()
            .id(what)
            .flex_none()
            .when(phone(), |d| d.px(px(kit::SIDES)).py(px(6.0)))
            .gap(px(tight(5.0)))
            .children(lines)
            .into_any_element()
    }

    /// The same for the list on the screen.
    pub fn quick_wants_grid(&self, cx: &mut Context<Self>) -> AnyElement {
        let wants = self.quick_wants();
        self.wants_grid("new for log", wants, &MARKED, cx, Self::set_quick_wants)
    }

    // One spot

    /// Country, distance, direction and what the logbook says.
    pub fn chosen_words(&self, spot: &Spot) -> String {
        let far = self.way_to_spot(spot);
        let country = t(self.spot_country(spot)).to_string();
        let mut all = vec![country];
        if let Some(way) = far {
            all.push(crate::units::exactly(way.km));
            all.push(format!("{:.0}°", way.bearing));
        }
        all.push(t(self.worked(spot).label()).to_string());
        all.push(t(self.who_words(&spot.call)).to_string());
        all.retain(|w| !w.is_empty());
        // Both can know the same.
        let mut said: Vec<String> = Vec::new();
        for part in all.iter().flat_map(|w| w.split(", ")) {
            if !said.iter().any(|s| s == part) {
                said.push(part.into());
            }
        }
        said.join(", ")
    }

    pub fn chosen_part(&self, cx: &mut Context<Self>) -> Parts {
        let Some(spot) = self.chosen_spot().cloned() else {
            return vec![words("This spot is not in the list any more.")];
        };
        let row = self.row_of(&spot);
        let inside = |part: AnyElement| {
            div()
                .flex_none()
                .when(phone(), |d| d.px(px(12.0)).py(px(4.0)))
                .child(part)
                .into_any_element()
        };
        let mut parts = vec![
            words(raw(self.chosen_words(&spot))),
            inside(self.known_lines(&row, now()).into_any_element()),
            heading("What to do now"),
        ];
        parts.extend(self.spot_steps(&spot, cx).into_iter().map(inside));
        parts.push(inside(self.plays_on().into_any_element()));
        parts.push(heading("More"));
        // The first two are steps above.
        let rest = self.spot_deeds(&spot).into_iter();
        let rest = rest.filter(|d| !matches!(d, Deed::Listen | Deed::Log));
        parts.extend(rest.map(|deed: Deed| {
            let spot = spot.clone();
            list_line(id("deed", deed.label()))
                .child(deed.label())
                .on_click(Self::act(cx, move |s| s.do_deed(deed, &spot)))
                .into_any_element()
        }));
        parts
    }

    pub fn earlier_spots_part(&self, cx: &mut Context<Self>) -> Parts {
        let Some(call) = &self.cluster.list.deeds.earlier else {
            return vec![words("Choose a station in the list first.")];
        };
        let now = now();
        let spots = self.cluster.spots.of(call);
        let mut parts = vec![heading(raw(call))];
        for spot in spots {
            let taken = spot.clone();
            let about = [spot.mode.as_str(), &spot.comment].into_iter();
            let about: Vec<_> = about.filter(|p| !p.is_empty()).collect();
            let name = format!("{} MHz", mhz(spot.frequency));
            let line = list_line(id("earlier", &spot.frequency.to_string()))
                .child(both_lines(name, raw(about.join(", "))))
                .child(
                    column()
                        .flex_none()
                        .items_end()
                        .child(age(now - spot.time))
                        .child(dim(raw(&spot.spotter)).text_size(px(small()))),
                )
                .on_click(Self::act(cx, move |s| {
                    s.tablet.sheet = None;
                    s.do_deed(Deed::Listen, &taken)
                }));
            parts.push(line.into_any_element());
        }
        parts.push(words(match self.cluster.nodes.is_empty() {
            true => "With the DX cluster on, the node is asked for more.",
            false => "The node was asked for more. What it knows appears here.",
        }));
        parts
    }

    // Spots of one's own

    /// What will be sent to Parks on the Air, before it is.
    pub fn park_part(&self, cx: &mut Context<Self>) -> Parts {
        let Some(spot) = self.park_spot() else {
            return vec![words("Choose a station in a park first.")];
        };
        let reference = spot.reference.as_ref().map_or("", |r| &r.1);
        let mut parts = vec![words(
            "This is sent to Parks on the Air, where everybody sees it. Only send it if you hear the station.",
        )];
        for (name, value) in [
            ("Station", spot.call.clone()),
            ("Park", reference.to_string()),
            ("Frequency", format!("{} MHz", mhz(spot.frequency))),
            ("Mode", spot.mode.clone()),
            ("Your callsign", spot.spotter.clone()),
        ] {
            let value = match value.is_empty() {
                true => "Missing".into(),
                false => raw(value),
            };
            parts.push(
                list_line(id("sent", name))
                    .cursor_default()
                    .child(dim(name).flex_1())
                    .child(bold(value))
                    .into_any_element(),
            );
        }
        parts.push(self.spot_field("Comment", PARK_COMMENT, "Loud here", cx));
        let label = match self.is_sending_to_park() {
            true => "Sending",
            false => "Send to Parks on the Air",
        };
        parts.push(choices([choice("send to park".into(), label, MAIN)
            .on_click(Self::act(cx, |s| {
                let done = s.send_to_park();
                s.or_say(done);
            }))]));
        parts
    }

    pub fn own_spot_part(&self, cx: &mut Context<Self>) -> Parts {
        let hz = self.heard_at();
        let place = hz.map_or("No receiver".into(), |hz| format!("{} MHz", mhz(hz)));
        vec![
            list_line("frequency to send".into())
                .cursor_default()
                .child(
                    self.label("Frequency of the receiver", "Send a spot", cx)
                        .flex_1(),
                )
                .child(bold(place))
                .into_any_element(),
            self.spot_field("Callsign you hear", CALL, "", cx),
            self.spot_field("Listens on", QSX, "Same frequency", cx),
            self.spot_field("Comment", COMMENT, "CW, loud here", cx),
            words(format!(
                "Everybody on the cluster sees it, with your callsign. {}.",
                self.may_spot_words()
            )),
            choices([choice("send spot".into(), "Send to everybody", MAIN)
                .on_click(Self::act(cx, Self::send_typed_spot))]),
        ]
    }
}
