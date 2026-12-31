// SPDX-License-Identifier: MPL-2.0

//! The DX spots screen: what one looks for above, who could be heard in the middle, and beside it the chosen station
//! with what to do next. Sources, filters, alarms and everything for those who know DX are behind buttons, so that
//! somebody who sees the screen for the first time is not lost. The words are in `cluster/easy.rs`.

use std::ops::Range;

use gpui::{ClickEvent, Context, Div, MouseButton, MouseDownEvent, div, px, rgb, uniform_list};
use perfect_sdr_cluster::BANDS;

use super::*;
use crate::cluster::console::{
    ANNOUNCEMENTS, BAND_MAP, CONSOLE, SPOTS, SUN, TABLE, USUAL_VIEWS, VIEW, WORLD,
};
use crate::cluster::deeds::Deed;
use crate::cluster::easy::{BEST, SOURCES, mode_choice_words};
use crate::cluster::list::{self, Row};
use crate::cluster::plain;
use crate::cluster::{
    AGE, ALARM, BAND, COUNTRIES, FIND, HAMQTH, MODE, ON_SCOPE, POTA, PROGRAM, REPORTER, SET,
    SKIMMERS, SOURCE, SWITCH, WEB, WORTH, age,
};
use crate::digital::kit;
use crate::reader::Rows;
use crate::screen::mhz;
use crate::turn_to::may_shrink;
use crate::words::prelude::*;
use crate::words::raw;

/// From this width on the choices above say what they mean, and the modes stand beside each other.
const WORDS: f32 = 1_180.0;
/// The card of the chosen station.
pub(super) const STATION: f32 = 400.0;
/// Below this width of the list a line has no mark for the logbook and no button of its own.
const NARROW: f32 = 660.0;

impl Station {
    pub(super) fn spots_wide(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let room = self.window.0 - RAIL;
        let has_words = room > wide(WORDS);
        let first = self.is_new_to_spots();
        let more = round("spot more page", "more", false).named("More");
        let head = self
            .head(Some("DX spots"), cx)
            .when(!first, |d| d.children(self.aim_tiles(has_words, cx)))
            .child(div().flex_1())
            .children(self.rotator_button(cx).map(may_shrink))
            .when(!first, |d| d.child(self.sources_button(cx)))
            .child(self.sheet_button("spot more page", Sheet::SpotMore, more, cx));
        let body = match first {
            true => self.first_look(cx),
            false => self.spots_body(room, has_words, cx),
        };
        vec![head.into_any_element(), body.into_any_element()]
    }

    fn sources_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let lamp = self
            .has_spot_source()
            .then(|| square(theme().levels[1], 9.0).rounded(px(2.0)));
        let sources = pill("spot sources", "", false)
            .children(lamp)
            .child(self.spot_sources_words());
        self.sheet_button("spot sources", Sheet::SpotSources, sources, cx)
    }

    /// Keep the first connection above the sample and the optional list preferences.
    fn first_look(&self, cx: &mut Context<Self>) -> Div {
        let heading = |picture, title: &'static str| {
            row()
                .flex_none()
                .gap(px(tight(9.0)))
                .child(icon(picture, wide(21.0), hue().text_strong))
                .child(headline(title))
        };
        let begin = pictured("begin spots", "listen", plain::BEGIN, MAIN)
            .h(px(sized(50.0, 40.0)))
            .on_click(Self::act(cx, Self::begin_spots));
        let start = card()
            .flex_none()
            .p(px(tight(20.0)))
            .gap(px(tight(14.0)))
            .child(
                row()
                    .flex_wrap()
                    .gap(px(tight(10.0)))
                    .child(headline(plain::WELCOME).text_size(px(letters(22.0))))
                    .child(div().flex_1())
                    .child(self.sources_button(cx)),
            )
            .child(
                row().flex_wrap().gap(px(tight(14.0))).child(begin).child(
                    dim("Starts web, POTA and WWFF spots without sending your callsign.")
                        .flex_1()
                        .min_w(px(wide(220.0)))
                        .whitespace_normal(),
                ),
            );
        let example = card()
            .flex_none()
            .p(px(tight(20.0)))
            .gap(px(tight(14.0)))
            .child(heading("globe", "Example spot"))
            .child(dim(plain::WHAT).whitespace_normal())
            .child(self.example_spot())
            .child(dim(plain::HOW).whitespace_normal());
        let choices = card()
            .flex_none()
            .p(px(tight(20.0)))
            .child(heading("dsp", crate::cluster::easy::AIM))
            .child(
                row()
                    .flex_wrap()
                    .gap(px(tight(8.0)))
                    .children(self.aim_tiles(true, cx)),
            );
        let welcome = column()
            .id("spot introduction")
            .size_full()
            .overflow_y_scroll()
            .gap(px(tight(10.0)))
            .child(start)
            .child(example)
            .child(choices);
        let welcome = div().flex_1().min_w_0().min_h_0().child(self.scrolls(
            "spot introduction",
            welcome,
            cx,
        ));
        let own = self.source_rows(cx);
        let own = column()
            .id("first sources")
            .pr(px(tight(10.0)))
            .flex_1()
            .min_h_0()
            .gap(px(tight(4.0)))
            .overflow_y_scroll()
            .children(own);
        let own = card()
            .flex_none()
            .min_h_0()
            .child(heading("dsp", "Sources"))
            .child(self.scrolls("first sources", own, cx));
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)))
            .map(|d| match self.is_upright() {
                true => d
                    .flex_col()
                    .child(welcome)
                    .child(own.w_full().h(gpui::relative(0.42))),
                false => d.child(welcome).child(own.w(px(wide(STATION)))),
            })
    }

    fn spots_body(&mut self, room: f32, has_words: bool, cx: &mut Context<Self>) -> Div {
        let view = self.option(VIEW);
        let upright = self.is_upright();
        // What stands beside the list: the chosen station, or the band maps of those who want the table.
        let beside = match view {
            TABLE => Some(self.spot_maps(cx)),
            SPOTS | BAND_MAP | WORLD => {
                let card = self.station_card(cx);
                Some(match upright {
                    true => card.w_full().h(gpui::relative(0.44)),
                    false => card.w(px(wide(STATION))),
                })
            }
            _ => None,
        };
        let taken = match (view, upright) {
            (SPOTS, false) => wide(STATION) + tight(10.0),
            _ => 0.0,
        };
        let shown = match self.spots_instead(cx) {
            Some(instead) => instead,
            None if view == TABLE => self.spot_list(cx),
            None if view == BAND_MAP => self.wide_maps(cx),
            None => self.easy_list(room - taken - tight(24.0), cx),
        };
        let list = column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(tight(8.0)))
            .child(self.view_row(cx))
            .child(shown)
            .children(self.shows_who_hears().then(|| self.heard_by_card(cx)));
        let both = div()
            .flex()
            .flex_1()
            .min_h_0()
            .gap(px(tight(10.0)))
            .map(|d| match upright && view != TABLE {
                true => d.flex_col().child(list).children(beside),
                false => d
                    .items_stretch()
                    .child(list)
                    .children(beside)
                    .children(self.person_beside(cx)),
            });
        column()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(8.0)))
            .child(self.spot_bar(has_words, cx))
            .child(both)
    }

    /// The bands with how much is going on there, the kind of mode, and the buttons for filters and alarms.
    fn spot_bar(&self, has_words: bool, cx: &mut Context<Self>) -> Div {
        let chosen = self.option(BAND);
        let all = kit::small_chip("all bands", "All bands", chosen == "All")
            .on_click(Self::act(cx, |s| s.set_option(BAND, "All")));
        let own = (chosen != "All" && !BANDS.iter().any(|b| b.name == chosen))
            .then(|| kit::small_chip("band as received", chosen, true));
        let bands = self.action().into_iter().map(|(band, count)| {
            let name = BANDS[band].name;
            let on = chosen == name;
            let color = match on {
                true => hue().selected_text,
                false => hue().text_dim,
            };
            kit::small_chip(format!("spot band {name}"), name, on)
                .gap(px(tight(6.0)))
                .when(count > 0, |d| {
                    d.child(
                        div()
                            .text_size(px(small() - 1.0))
                            .font_weight(gpui::FontWeight::NORMAL)
                            .text_color(rgb(color))
                            .child(count.to_string()),
                    )
                })
                .named(format!("{name}, {count} spots"))
                .on_click(Self::act(cx, move |s| s.choose_band(band)))
        });
        let bands: Vec<_> = bands.collect();
        let bands = row()
            .id("spot bands")
            .flex_1()
            .min_w_0()
            .gap(px(tight(6.0)))
            .overflow_x_scroll()
            .child(all)
            .children(own)
            .children(bands)
            .children(self.info("Where the action is", cx));
        let modes = match has_words {
            true => {
                let all = Self::entries(MODE).into_iter();
                let all = all.map(|m| (m, mode_choice_words(m)));
                Self::segments(MODE, all, Some(self.option(MODE)), cx, |s, m| {
                    s.set_option(MODE, m)
                })
            }
            false => {
                let button = kit::small_chip("spot mode", "", false)
                    .gap(px(tight(6.0)))
                    .child(mode_choice_words(self.option(MODE)))
                    .child(dim(DOWN));
                self.list_button(MODE, button, cx)
            }
        };
        let filtered = self.filters_in_use();
        let filters = pictured(
            "spot filters",
            "dsp",
            match filtered {
                0 => "Filters".to_string(),
                n => format!("Filters, {n}"),
            },
            filtered > 0,
        );
        let alarms = match self.silence_words() {
            Some(words) => pill("spot bells", words, false).text_color(rgb(hue().transmit_text)),
            None => pictured("spot bells", "bell", "Alarms", false),
        };
        let small = |d: Stateful<Div>| d.h(px(sized(38.0, 30.0))).px(px(tight(11.0)));
        row()
            .flex_none()
            .w_full()
            .gap(px(tight(8.0)))
            .child(bands)
            .child(modes)
            .child(self.sheet_button("spot filters", Sheet::SpotShow, small(filters), cx))
            .child(self.sheet_button("spot bells", Sheet::SpotBells, small(alarms), cx))
    }

    /// How many of the filters behind the button leave something out.
    pub fn filters_in_use(&self) -> usize {
        let options = [SET, PROGRAM, WORTH, list::CONTINENT, list::HEARD_IN, SOURCE];
        let options = options.iter().filter(|o| self.option(o) != "All").count();
        let texts = [FIND, list::LEFT_OUT, list::WANTS];
        let texts = texts.iter().filter(|t| !self.text(t).trim().is_empty());
        options + texts.count() + usize::from(self.is_on(list::NO_DOUBTFUL))
    }

    /// The name of what is shown, and the choice between the list, the table and the maps.
    fn view_row(&self, cx: &mut Context<Self>) -> Div {
        let view = self.option(VIEW);
        let title = match view {
            SPOTS => plain::TITLE,
            other => other,
        };
        let about = match view {
            SPOTS => self.aim_words(),
            _ => "",
        };
        // One of the others has a button while it is shown, so that it is clear where one is.
        let other = (!USUAL_VIEWS.contains(&view)).then_some(view);
        let views = USUAL_VIEWS.into_iter().chain(other).map(|v| (v, v));
        let views = Self::segments("spot views", views, Some(view), cx, |s, v| {
            s.set_option(VIEW, v)
        });
        row()
            .flex_none()
            .w_full()
            .pl(px(tight(6.0)))
            .gap(px(tight(10.0)))
            .child(kit::heading(title))
            .children(self.info(VIEW, cx))
            .child(dim(about).flex_1().min_w_0().truncate())
            .child(views)
    }

    /// Everybody who was spotted and fits what is looked for, each in plain words.
    fn easy_list(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let rows = self.spot_rows();
        let narrow = width < wide(NARROW);
        let list = Rows::of("easy spots", rows.len());
        let handle = list.scroll();
        let chosen = self.chosen_spot().map(|s| (s.call.clone(), s.frequency));
        let shown = rows.clone();
        let lines = uniform_list(
            "easy spots",
            rows.len(),
            cx.processor(move |this: &mut Self, range: Range<usize>, _, cx| {
                let now = now();
                list.lines(&shown, range, |i, row| {
                    let on = chosen
                        .as_ref()
                        .is_some_and(|(c, hz)| *c == row.spot.call && *hz == row.spot.frequency);
                    this.easy_row(i, row, on, narrow, now, cx)
                })
            }),
        )
        .track_scroll(&handle);
        let empty = rows
            .is_empty()
            .then(|| dim(self.why_no_easy_spots()).flex_none().p(px(tight(10.0))));
        let hint = (self.spot_aim() == BEST && !rows.is_empty()).then(|| {
            dim("A station that was heard near you is one you can probably hear too.")
                .flex_none()
                .px(px(tight(10.0)))
                .pt(px(tight(6.0)))
                .text_size(px(small()))
        });
        let credit = self.is_on(WEB).then(|| {
            dim(HAMQTH)
                .flex_none()
                .px(px(tight(10.0)))
                .text_size(px(small()))
        });
        card()
            .flex_1()
            .min_h_0()
            .px(px(tight(8.0)))
            .py(px(tight(6.0)))
            .gap(px(0.0))
            .children(empty)
            .child(lines.flex_1().min_h_0())
            .children(hint)
            .children(credit)
    }

    fn easy_row(
        &self,
        i: usize,
        row: &Row,
        on: bool,
        narrow: bool,
        now: f64,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let spot = &row.spot;
        let (pressed, asked, held, heard) =
            (spot.clone(), spot.clone(), spot.clone(), spot.clone());
        let (who, heard_width) = match narrow {
            true => (150.0, 176.0),
            false => (176.0, 214.0),
        };
        let listen = match on && self.is_tuned_to(spot) {
            true => dim("Playing").text_size(px(small())).into_any_element(),
            false => kit::small_chip("listen there", "Listen", false)
                .named(format!("Listen to {}", spot.call))
                .on_click(Self::act(cx, move |s| s.do_deed(Deed::Listen, &heard)))
                .into_any_element(),
        };
        crate::theme::row()
            .id(("easy spot", i))
            .relative()
            .w_full()
            .h(px(sized(58.0, 50.0)))
            .px(px(tight(10.0)))
            .gap(px(tight(12.0)))
            .rounded(px(tight(7.0)))
            .border_b_1()
            .border_color(rgb(hue().line))
            .cursor_pointer()
            .whitespace_nowrap()
            .when(self.has_rung(spot), |d| d.bg(clear(hue().wanted, 0x22)))
            .when(on, |d| d.bg(rgb(hue().button)).pressed(true))
            .when(spot.doubtful, |d| d.opacity(0.55))
            .hover(|d| d.bg(rgb(hue().button)))
            .child(self.who_cell(row).flex_none().w(px(wide(who))))
            .child(
                self.what_cell(row)
                    .flex_1()
                    .flex_basis(px(wide(heard_width))),
            )
            .child(
                self.heard_cell(row, now)
                    .flex_1()
                    .flex_basis(px(wide(heard_width))),
            )
            .when(!narrow, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_none()
                        .w(px(wide(116.0)))
                        .children(self.mark_cell(row)),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .justify_end()
                        .w(px(wide(78.0)))
                        .child(listen),
                )
            })
            .child(Self::long_press(cx, move |s, position| {
                s.open_spot_menu(&held, position)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    s.open_spot_menu(&asked, event.position);
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |s, event: &ClickEvent, _, cx| {
                cx.stop_propagation();
                (s.editing, s.popup) = (None, None);
                s.press_spot(&pressed, event.click_count());
                cx.notify();
            }))
    }

    /// The chosen station: what is known about it, and what to do next.
    fn station_card(&self, cx: &mut Context<Self>) -> Div {
        let Some(row) = self.chosen_row() else {
            return card().flex_none().min_h_0().child(
                dim(plain::NOBODY)
                    .text_size(px(normal() + 1.0))
                    .line_height(px(wide(22.0))),
            );
        };
        let spot = row.spot.clone();
        let place = match row.way {
            Some(way) => format!("{}, {:.0}°", self.where_words(&row), way.bearing),
            None => self.where_words(&row),
        };
        let head = crate::theme::row()
            .flex_none()
            .gap(px(tight(10.0)))
            .whitespace_nowrap()
            .child(
                bold(raw(self.zeros(&spot.call)))
                    .flex_none()
                    .text_size(px(normal() + 4.0))
                    .text_color(rgb(hue().text_strong)),
            )
            .child(dim(place).flex_1().min_w_0().truncate())
            .child(close("not chosen").on_click(Self::act(cx, |s| s.cluster.list.chosen = None)));
        let extras = wrap(self.spot_extras(&spot, cx));
        let content = column()
            .id("chosen station")
            .pr(px(tight(8.0)))
            .flex_1()
            .min_h_0()
            .gap(px(tight(9.0)))
            .overflow_y_scroll()
            .child(self.known_lines(&row, now()))
            .child(above("What to do now"))
            .children(self.spot_steps(&spot, cx))
            .child(extras.flex_none().pt(px(tight(4.0))));
        card()
            .flex_none()
            .min_h_0()
            .child(head)
            .child(self.scrolls("chosen station", content, cx))
            .child(self.plays_on())
    }

    /// The band maps in the place of the list, as many as there is room for.
    fn wide_maps(&self, cx: &mut Context<Self>) -> Div {
        let shown = self.maps_here(self.maps_side_by_side());
        let tabs = row()
            .flex_none()
            .flex_wrap()
            .gap(px(5.0))
            .children(self.map_tabs(&shown, cx));
        let cards = shown.iter().map(|map| {
            card()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .p(px(tight(10.0)))
                .child(self.band_map(*map, cx))
        });
        let cards: Vec<_> = cards.collect();
        column()
            .flex_1()
            .min_h_0()
            .gap(px(tight(8.0)))
            .child(tabs)
            .child(
                row()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .gap(px(tight(10.0)))
                    .children(cards),
            )
    }

    /// What a source does at the moment, below its switch.
    pub(super) fn source_words((words, wrong): (String, bool)) -> Div {
        div()
            .flex_none()
            .text_size(px(small()))
            .text_color(rgb(if wrong {
                hue().transmit_text
            } else {
                hue().text_dim
            }))
            .child(words)
    }

    /// Where spots come from: each source with what it is, its switch, and what it does at the moment.
    fn source_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut parts: Vec<AnyElement> = Vec::new();
        for (key, name, about) in SOURCES {
            let state = match (self.is_on(key), key) {
                (false, _) => Vec::new(),
                (_, SWITCH) => self.node_states(),
                (_, POTA) => vec![self.pota_words()],
                _ => vec![self.spot_list_words(key)],
            };
            let credit = (key == WEB && self.is_on(WEB)).then(|| (HAMQTH.to_string(), false));
            let words = column()
                .flex_1()
                .min_w_0()
                .child(self.label(name, key, cx))
                .child(
                    dim(about)
                        .text_size(px(small()))
                        .line_height(px(wide(17.0))),
                )
                .children(state.into_iter().chain(credit).map(Self::source_words));
            let switch = checkbox(key, self.is_on(key))
                .named(name)
                .on_click(Self::act(cx, move |s| s.toggle(key)));
            let line = line().py(px(tight(10.0))).child(words).child(switch);
            parts.push(line.into_any_element());
        }
        if self.is_on(SWITCH) {
            let heading = self.connection_heading();
            parts.extend(heading.map(|w| dim(w).flex_none().into_any_element()));
            let skimmers = self.switch_row(SKIMMERS, SKIMMERS, cx);
            parts.push(skimmers.into_any_element());
        }
        let connection = line()
            .id("connection")
            .relative()
            .cursor_pointer()
            .child(div().flex_1().child("Nodes, signing in and commands"))
            .child(dim(MORE).flex_none());
        parts.push(
            self.sheet_button("connection", Sheet::Cluster, connection, cx)
                .into_any_element(),
        );
        parts.push(self.option_row(REPORTER, REPORTER, cx).into_any_element());
        if self.option(REPORTER) != "Off" {
            parts.push(Self::source_words(self.reporter_words()).into_any_element());
        }
        parts
    }

    /// A sheet whose content can be longer than the window is high.
    fn rolling_sheet(
        &self,
        id: &'static str,
        title: &'static str,
        parts: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> Div {
        let list = column()
            .id(id)
            .pr(px(tight(10.0)))
            .flex_1()
            .min_h_0()
            .gap(px(tight(9.0)))
            .overflow_y_scroll()
            .children(parts);
        column()
            .min_h_0()
            .max_h(px((self.window.1 - 130.0).max(240.0)))
            .child(self.sheet_head(title, cx))
            .child(self.scrolls(id, list, cx))
    }

    pub(super) fn spot_sources_sheet(&self, cx: &mut Context<Self>) -> Div {
        let parts = self.source_rows(cx);
        self.rolling_sheet("spot sources list", "Where the list comes from", parts, cx)
    }

    /// Everything that leaves spots out, but for the kind of mode, which stands above the list.
    pub(super) fn spot_show_sheet(&self, cx: &mut Context<Self>) -> Div {
        let mut parts: Vec<AnyElement> = Vec::new();
        for (name, key) in [
            ("Activity", PROGRAM),
            ("For the logbook", WORTH),
            ("Continent", list::CONTINENT),
            ("Heard in", list::HEARD_IN),
            ("Source", SOURCE),
            ("Not older than", AGE),
            ("Band", BAND),
        ] {
            parts.push(self.option_row(name, key, cx).into_any_element());
        }
        parts.push(
            self.named_field("Find", FIND, "Callsign, country, park", cx)
                .into_any_element(),
        );
        parts.push(
            self.named_field("Leave out", list::LEFT_OUT, "Q2XYZ, Q3*", cx)
                .into_any_element(),
        );
        let doubtful = self.switch_row(list::NO_DOUBTFUL, list::NO_DOUBTFUL, cx);
        parts.push(doubtful.into_any_element());
        let new = self.label("New for the logbook", list::WANTS, cx);
        parts.push(new.pt(px(tight(4.0))).into_any_element());
        parts.push(self.quick_wants_grid(cx));
        parts.push(above("Filters of your own").into_any_element());
        parts.push(self.option_row("Filter", SET, cx).into_any_element());
        let own = line()
            .id("own filters")
            .relative()
            .cursor_pointer()
            .child(self.label("Own filters", "Own filters", cx).flex_1())
            .child(dim(format!("{} {MORE}", self.cluster.kept.filters.len())));
        parts.push(
            self.sheet_button("own filters", Sheet::SpotFilters, own, cx)
                .into_any_element(),
        );
        self.rolling_sheet("spot filter list", "Filters", parts, cx)
    }

    pub(super) fn spot_bells_sheet(&self, cx: &mut Context<Self>) -> Div {
        let mut parts = vec![
            dim("The app tells you when somebody you wait for is on the air.")
                .flex_none()
                .into_any_element(),
            self.named_field("Tell me about", ALARM, "Q1ABC, 3Y*, DE-0001", cx)
                .into_any_element(),
            self.switch_row("New countries", COUNTRIES, cx)
                .into_any_element(),
        ];
        parts.extend(self.alarm_block(cx));
        self.rolling_sheet("spot bell list", "Alarms", parts, cx)
    }

    /// What is needed less often, and what only those need who know DX.
    pub(super) fn spot_more_sheet(&self, cx: &mut Context<Self>) -> Div {
        let count = self.cluster.spots.len();
        let deed =
            |id: &'static str, name: &'static str, cx: &mut Context<Self>, run: fn(&mut Self)| {
                line()
                    .id(id)
                    .cursor_pointer()
                    .child(div().flex_1().child(name))
                    .child(dim(MORE).flex_none())
                    .on_click(Self::act(cx, move |s| {
                        s.tablet.sheet = None;
                        run(s)
                    }))
                    .into_any_element()
            };
        let mut parts = vec![
            deed(
                "more send",
                "Tell others about a station",
                cx,
                Self::open_send_spot,
            ),
            deed("more said", ANNOUNCEMENTS, cx, |s| {
                s.set_option(VIEW, ANNOUNCEMENTS)
            }),
            deed("more sun", "Sun and band conditions", cx, |s| {
                s.set_option(VIEW, SUN)
            }),
            self.switch_row(ON_SCOPE, ON_SCOPE, cx).into_any_element(),
            self.switch_row(list::BELOW_LISTEN, list::BELOW_LISTEN, cx)
                .into_any_element(),
            self.switch_row(list::BELOW_LOG, list::BELOW_LOG, cx)
                .into_any_element(),
        ];
        let beside = crate::lookup::BESIDE;
        parts.push(self.switch_row(beside, beside, cx).into_any_element());
        parts.push(above("For those who know DX").into_any_element());
        parts.push(deed("more console", "Console of the cluster", cx, |s| {
            s.set_option(VIEW, CONSOLE)
        }));
        parts.push(deed("more look", "Look of the table", cx, |s| {
            s.open_around_list(crate::cluster::deeds::SpotPart::Columns)
        }));
        parts.push(deed("more copy", "Copy list", cx, Self::copy_spots));
        parts.push(deed("more save", "Save list", cx, |s| {
            s.wish_spot_file(crate::cluster::deeds::SpotFile::List)
        }));
        parts.push(above(list::CLICK).into_any_element());
        parts.push(self.option_chips(list::CLICK, cx).into_any_element());
        for name in [list::KEEP_MODE, list::TURNS, list::SPLITS] {
            parts.push(self.switch_row(name, name, cx).into_any_element());
        }
        parts.extend(self.map_controls(cx));
        parts.push(
            row()
                .flex_none()
                .pt(px(tight(4.0)))
                .child(
                    pictured("clear", "trash", format!("Clear {count}"), false)
                        .on_click(Self::act(cx, |s| s.cluster.spots.clear())),
                )
                .into_any_element(),
        );
        self.rolling_sheet("spot more list", "More", parts, cx)
    }

    /// Who received the user.
    fn heard_by_card(&self, cx: &mut Context<Self>) -> Div {
        let now = now();
        let heard = self.hearers();
        let line = |cells: [String; 6]| {
            let [time, hz, call, mode, grid, level] = cells;
            let cell = |width: f32, t: String| div().flex_none().w(px(wide(width))).child(t);
            row()
                .w_full()
                .flex_none()
                .min_h(px(tight(32.0)))
                .px(px(tight(10.0)))
                .gap(px(tight(12.0)))
                .whitespace_nowrap()
                .child(cell(48.0, time))
                .child(cell(76.0, hz))
                .child(cell(98.0, call))
                .child(cell(44.0, mode))
                .child(cell(80.0, grid))
                .child(cell(60.0, level))
        };
        let rows = heard.iter().take(100).map(|r| {
            let level = r.level.map_or(String::new(), |l| format!("{l} dB"));
            let (hz, grid) = (mhz(r.frequency), r.receiver_grid.clone());
            line([
                age(now - r.time),
                hz,
                r.receiver.clone(),
                r.mode.clone(),
                grid,
                level,
            ])
        });
        let list = column()
            .id("heard by")
            .pr(px(tight(8.0)))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(rows)
            .when(heard.is_empty(), |d| {
                d.child(dim(self.why_nobody_hears()).p(px(tight(10.0))))
            });
        let title = format!("Who hears me, {}", heard.len());
        card()
            .flex_none()
            .h(gpui::relative(0.32))
            .px(px(tight(8.0)))
            .child(
                self.label(title, "Who hears me", cx)
                    .px(px(tight(10.0)))
                    .font_weight(BOLD),
            )
            .child(self.scrolls("heard by", list, cx))
    }

    pub(super) fn send_spot_sheet(&self, cx: &mut Context<Self>) -> Div {
        column()
            .child(self.sheet_head("Send a spot", cx))
            .children(self.own_spot_part(cx))
    }
}
