// SPDX-License-Identifier: MPL-2.0

//! The list of satellites on a computer, the passes, and the menus above them.

use std::sync::Arc;

use gpui::{Context, Div, div, px, rgb, uniform_list};

use super::satellites::wait;
use super::*;
use crate::catalog::{self, Entry, Only, ways};
use crate::orbit::{self, Outlook, SATELLITES};
use crate::passes;
use crate::qo100;
use crate::reader::Rows;
use crate::sat::tuning::DOWNLINK;
use crate::sat::{View, lists};
use crate::transceiver::beside::UPLINK;
use crate::windows::Module;
use crate::words::prelude::*;

/// The window has room for the passes beside the numbers below the map.
const ROOMY: f32 = 1700.0;

impl Station {
    pub(super) fn is_roomy(&self) -> bool {
        self.window.0 >= ROOMY
    }

    /// The left side of the screen: the satellites, and the passes if there is no room for them elsewhere.
    pub(super) fn satellite_side(&self, cx: &mut Context<Self>) -> Div {
        let located = self.sky.home().is_some();
        let passes = (located && !self.is_roomy()).then(|| self.pass_list(cx).flex_1());
        let summary = match self.sat.view {
            View::Map if located => self.next_pass_card(cx),
            // These views already have a location action in their main pane.
            View::Passes | View::Schedule | View::Together => None,
            _ if !located => Some(self.satellite_location(cx)),
            _ => None,
        };
        column()
            .size_full()
            .gap(px(8.0))
            .children(summary)
            .child(self.satellite_list(cx).flex_1())
            .children(passes)
    }

    fn satellite_location(&self, cx: &mut Context<Self>) -> AnyElement {
        let map = self.sat.view == View::Map;
        let heading = row()
            .gap(px(8.0))
            .child(headline("Next passes").flex_1().min_w_0().truncate())
            .when(
                map && self.is_roomy() && !self.is_out(Module::Passes),
                |d| {
                    d.children(self.info("Pass timeline", cx))
                        .children(self.out_button(Module::Passes, cx))
                },
            );
        let missing = !self.sky.is_loading()
            && self
                .satellites_wanted()
                .iter()
                .all(|i| self.sky.orbit(*i).is_none());
        card()
            .flex_none()
            .p(px(14.0))
            .child(heading)
            .child(
                dim("Set your station location to see when satellites pass overhead.")
                    .text_size(px(small()))
                    .whitespace_normal(),
            )
            .child(
                row()
                    .gap(px(8.0))
                    .child(
                        pill("satellite location", "My location", MAIN)
                            .on_click(Self::act(cx, |s| s.open_settings("Station"))),
                    )
                    .when(missing, |d| {
                        d.child(
                            chip("update orbits", "Update", false)
                                .on_click(Self::act(cx, Self::update_orbits)),
                        )
                    }),
            )
            .into_any_element()
    }

    /// The same time window, elevation cutoff and groups as the pass list.
    /// Following another satellite is an explicit action, never a timer event.
    fn next_pass_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pass = *self.passes_shown().into_iter().next()?;
        let now = now();
        let (title, countdown) = if pass.rise <= now {
            ("In view", format!("{} left", wait(pass.set - now)))
        } else {
            ("Next pass", format!("in {}", wait(pass.rise - now)))
        };
        let times = format!(
            "{}–{}",
            self.sat_minute(pass.rise),
            self.sat_minute(pass.set)
        );
        Some(
            card()
                .id("upcoming pass")
                .named(crate::words::raw(format!(
                    "{} · {} · {} {} · {}",
                    crate::words::t(title),
                    pass.satellite().name,
                    times,
                    crate::words::t(self.sat_zone()),
                    crate::words::t(countdown.clone())
                )))
                .flex_none()
                .p(px(13.0))
                .gap(px(5.0))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(hue().button_hover)))
                .child(
                    row()
                        .justify_between()
                        .child(dim(title).text_size(px(small())))
                        .child(
                            bold(countdown)
                                .text_size(px(small()))
                                .text_color(rgb(hue().text_strong)),
                        ),
                )
                .child(
                    row()
                        .gap(px(8.0))
                        .child(
                            headline(pass.satellite().name)
                                .text_size(px(19.0))
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .child(dim(MORE)),
                )
                .child(
                    row()
                        .gap(px(5.0))
                        .text_size(px(small()))
                        .child(times)
                        .child(dim(self.sat_zone()))
                        .child(div().flex_1())
                        .child(dim(format!("up to {:.0}° high", pass.highest))),
                )
                .on_click(Self::act(cx, move |s| {
                    s.track(pass.satellite);
                    s.pass = pass.number;
                    s.back_to_now();
                }))
                .into_any_element(),
        )
    }

    /// The favorites, or all satellites that send something.
    pub(super) fn satellite_list(&self, cx: &mut Context<Self>) -> Div {
        let every = self.tablet.every;
        let choice = Self::segments(
            "which satellites",
            [
                (false, if desk() { "Favorites" } else { "Passes" }),
                (true, "All satellites"),
            ],
            Some(every),
            cx,
            |s, all| match all {
                true => s.look_for_satellite(),
                false => (s.tablet.every, s.editing) = (false, None),
            },
        );
        let part = card()
            .min_h_0()
            .pt(px(8.0))
            .pb(px(4.0))
            .gap(px(6.0))
            .child(row().flex_none().child(choice.flex_1()));
        match every {
            true => self.every_satellite(part, cx),
            false => self.favorites(part, cx),
        }
    }

    pub(super) fn star_mark(&self, on: bool) -> Stateful<Div> {
        let (name, color) = match on {
            true => ("starred", self.mark_color()),
            false => ("star", hue().text_dim),
        };
        row()
            .id("star")
            .flex_none()
            .justify_center()
            .size(px(28.0))
            .my(px(-4.0))
            .cursor_pointer()
            .child(icon(name, 17.0, color))
            .named("Favorite")
            .pressed(on)
    }

    fn favorites(&self, part: Div, cx: &mut Context<Self>) -> Div {
        let now = now();
        let mut groups: [Vec<Stateful<Div>>; 2] = Default::default();
        let mut shown = self.satellites_wanted();
        // The followed one stays in sight, also if it is no favorite.
        if !shown.contains(&self.tracked) {
            shown.push(self.tracked);
        }
        for i in shown {
            let satellite = &SATELLITES[i];
            let chosen = i == self.tracked;
            let outlook = self.sky.outlook(i, now);
            let fixed = matches!(outlook, Outlook::Fixed(_)) || qo100::is_it(i);
            let (about, left) = match outlook {
                Outlook::Pass(p) => {
                    let up = p.rise <= now;
                    let about = match (desk(), up) {
                        (true, _) => format!("Max {:.0}°", p.highest),
                        (false, true) => format!("in view, up to {:.0}°", p.highest),
                        (false, false) => format!("next up to {:.0}°", p.highest),
                    };
                    let left = if up {
                        format!("{} left", wait(p.set - now))
                    } else {
                        wait(p.rise - now)
                    };
                    (about, left)
                }
                Outlook::Fixed(true) => ("always in view".into(), String::new()),
                Outlook::Fixed(false) => ("never in view".into(), String::new()),
                Outlook::NoLocation => ("your location is missing".into(), String::new()),
                Outlook::NoData => ("no orbit yet".into(), String::new()),
                Outlook::Never => ("no pass in ten days".into(), String::new()),
            };
            let ways = ways(satellite.sends());
            let item = line()
                .id(("satellite", i))
                .cursor_pointer()
                .px(px(9.0))
                .when(chosen, |d| d.bg(rgb(hue().button)).rounded(px(7.0)));
            let item = if desk() {
                let frequency = satellite
                    .channels
                    .first()
                    .filter(|c| c.down > 0.0)
                    .map_or_else(
                        || ways.to_string(),
                        |c| format!("{ways} · {:.4} MHz", c.down),
                    );
                let status = match outlook {
                    Outlook::NoLocation => None,
                    Outlook::NoData if self.sky.is_loading() => None,
                    _ => Some(about),
                };
                item.min_h(px(48.0))
                    .gap(px(6.0))
                    .pressed(chosen)
                    .hover(|d| d.bg(rgb(hue().button_hover)))
                    .when(chosen, |d| {
                        d.border_l_2().border_color(rgb(self.mark_color()))
                    })
                    .child(two_lines(satellite.name, frequency))
                    .child(
                        column()
                            .items_end()
                            .max_w(px(116.0))
                            .when(!left.is_empty(), |d| d.child(bold(left)))
                            .children(
                                status.map(|text| dim(text).text_size(px(small())).truncate()),
                            ),
                    )
            } else {
                item.child(two_lines(satellite.name, format!("{ways}, {about}")))
                    .child(dim(left).flex_none())
            };
            let line = item
                .child(self.star_mark(self.has_satellite(i)).on_click(cx.listener(
                    move |s, _: &gpui::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        s.star(i);
                        cx.notify();
                    },
                )))
                .on_click(Self::act(cx, move |s| {
                    s.track(i);
                    s.tablet.ahead = false;
                }));
            groups[usize::from(fixed)].push(line);
        }
        let [moving, fixed] = groups;
        let add = chip("add satellite", "+ Add satellite", false)
            .mt(px(8.0))
            .on_click(Self::act(cx, Self::look_for_satellite));
        let list = column()
            .id("satellites")
            .pr(px(8.0))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .when(!moving.is_empty(), |d| {
                d.child(above(if desk() {
                    "Moving satellites"
                } else {
                    "Moving, they come by"
                }))
                .children(moving)
            })
            .when(!fixed.is_empty(), |d| {
                d.child(
                    above(if desk() {
                        "Fixed"
                    } else {
                        "Fixed, always at the same place"
                    })
                    .pt(px(9.0)),
                )
                .children(fixed)
            })
            .child(add);
        let groups = !self.sat.lists.groups.is_empty();
        let shown = groups.then(|| self.option_row("Shown", lists::SHOWN, cx));
        part.children(shown)
            .child(self.scrolls("satellites", list, cx))
    }

    fn every_satellite(&self, part: Div, cx: &mut Context<Self>) -> Div {
        let text = self.text(catalog::FIND).trim();
        let found = self.all_satellites(text, self.tablet.only);
        let note = self.catalog_note(found.len());
        let only = Self::segments(
            "only",
            [
                (Only::All, "All"),
                (Only::Talk, "RX+TX"),
                (Only::Pictures, "SSTV"),
                (Only::Weather, "Weather"),
                (Only::Fixed, "Fixed"),
            ],
            Some(self.tablet.only),
            cx,
            |s, only| s.tablet.only = only,
        );
        let list = Rows::of("every satellite", found.len());
        let handle = list.scroll();
        let rows = uniform_list(
            "every satellite",
            found.len(),
            cx.processor(
                move |this: &mut Self, range: std::ops::Range<usize>, _, cx| {
                    list.lines(&found, range, |_, line| this.entry_line(line, cx))
                },
            ),
        )
        .track_scroll(&handle);
        part.child(self.named_field("Name or number", catalog::FIND, "Such as AO-91", cx))
            .child(row().flex_none().child(only.flex_1()))
            .child(dim(note).text_size(px(small())).whitespace_normal())
            .child(rows.flex_1().min_h_0())
    }

    fn entry_line(&self, entry: &Arc<Entry>, cx: &mut Context<Self>) -> AnyElement {
        let chosen = SATELLITES[self.tracked].number == entry.number;
        let (open, star) = (entry.clone(), entry.clone());
        line()
            .id(("entry", entry.number as usize))
            .w_full()
            .h(px(43.0))
            .cursor_pointer()
            .px(px(9.0))
            .when(chosen, |d| d.bg(rgb(hue().button)).rounded(px(7.0)))
            .child(two_lines(entry.name.clone(), entry.about()))
            .child(
                self.star_mark(self.is_favorite(entry.number))
                    .on_click(cx.listener(move |s, _: &gpui::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        s.star_entry(&star);
                        cx.notify();
                    })),
            )
            .on_click(Self::act(cx, move |s| {
                s.open_entry(&open);
                s.tablet.ahead = false;
            }))
            .into_any_element()
    }

    /// Shows all satellites, ready to type a name.
    pub fn look_for_satellite(&mut self) {
        self.texts.insert(catalog::FIND, String::new());
        if self.phone.on {
            return self.open_all_satellites();
        }
        self.show(Screen::Satellites);
        self.leave_signal();
        self.tablet.every = true;
        self.edit(catalog::FIND);
    }

    /// The passes of the next hours, as a picture and as a table.
    pub(super) fn passes_card(&self, cx: &mut Context<Self>) -> AnyElement {
        self.or_away(
            Module::Passes,
            |s, cx| {
                let shown = s.passes_shown();
                let count = match shown.len() {
                    1 => "1 pass".to_string(),
                    n => format!("{n} passes"),
                };
                let content = match shown.is_empty() {
                    true => column().p(px(14.0)).child(s.pass_help(cx)),
                    false => column()
                        .flex_1()
                        .min_h_0()
                        .child(s.timeline(&shown, cx))
                        .child(s.pass_table(&shown, cx)),
                };
                card()
                    .size_full()
                    .min_h_0()
                    .p(px(10.0))
                    .gap(px(6.0))
                    .child(
                        row()
                            .flex_none()
                            .gap(px(10.0))
                            .child(headline(format!("Next {} hours", s.hours())))
                            .children(s.info("Pass timeline", cx))
                            .child(dim(count).flex_1())
                            .children(s.out_button(Module::Passes, cx)),
                    )
                    .child(content)
                    .into_any_element()
            },
            cx,
        )
    }

    /// The buttons at the top, each with a menu.
    pub(super) fn satellite_menus(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let menu = |key: &'static str, name: &'static str, sheet, cx: &mut Context<Self>| {
            let open = self.tablet.sheet == Some(sheet);
            self.sheet_button(key, sheet, pill(key, format!("{name} {DOWN}"), open), cx)
                .into_any_element()
        };
        let rotator = self.rotator_button(cx).map(|b| b.into_any_element());
        let menus = [
            self.alarm_button(cx).into_any_element(),
            menu("follows", "Radio follows", Sheet::Follows, cx),
            menu("passes", "Passes", Sheet::Passes, cx),
            menu("pass recording", "Recording", Sheet::PassRecording, cx),
            menu(
                "orbits",
                match self.old_orbits().is_empty() {
                    true => "Orbit data",
                    false => "Old orbit data",
                },
                Sheet::Orbits,
                cx,
            ),
            menu("on map", "On the map", Sheet::OnMap, cx),
        ];
        rotator.into_iter().chain(menus).collect()
    }

    /// A line that does something and closes the menu.
    pub(super) fn deed(
        name: &'static str,
        picture: &'static str,
        run: fn(&mut Self),
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        line()
            .id(name)
            .cursor_pointer()
            .child(icon(picture, 17.0, hue().text))
            .child(div().flex_1().child(name))
            .on_click(Self::act(cx, move |s| {
                s.tablet.sheet = None;
                run(s)
            }))
    }

    pub(super) fn follows_sheet(&self, cx: &mut Context<Self>) -> Div {
        let words = self.radio_words();
        let words = words.map(|w| above(w).whitespace_normal().pb(px(tight(4.0))));
        let more = Self::deed(
            "Corrections and converters",
            "dsp",
            |s| s.show_sat(View::Radio),
            cx,
        );
        column()
            .child(self.sheet_head("Radio follows", cx))
            .children(words)
            .child(
                column()
                    .child(self.option_row("Receive frequency", DOWNLINK, cx))
                    .child(self.option_row("Send frequency", UPLINK, cx))
                    .child(Self::deed(
                        "Suggest for this radio",
                        "own",
                        Self::suggest_ways,
                        cx,
                    ))
                    .child(more)
                    .child(self.switch_row("Doppler shift", "Doppler", cx))
                    .child(self.switch_row("Tune when it rises", "Follow receive", cx))
                    .child(
                        self.switch_row("Show where to send", "Follow send", cx)
                            .border_b_0(),
                    ),
            )
    }

    pub(super) fn pass_recording_sheet(&self, cx: &mut Context<Self>) -> Div {
        column().child(self.sheet_head("Recording", cx)).child(
            column()
                .child(self.switch_row("Record every pass", passes::EVERY, cx))
                .child(self.option_row("Record as", passes::RECORD_AS, cx))
                .child(self.switch_row("Record audio now", "Record audio", cx))
                .child(self.switch_row("Record spectrum now", "Record spectrum", cx))
                .child(Self::deed(
                    "Recordings",
                    "folder",
                    |s| s.open_recordings = true,
                    cx,
                ))
                .child(
                    Self::deed("Decode SSTV", "sstv", |s| s.show(Screen::Sstv), cx).border_b_0(),
                ),
        )
    }

    pub(super) fn orbits_sheet(&self, cx: &mut Context<Self>) -> Div {
        let satellite = &SATELLITES[self.tracked];
        let update = line()
            .child(two_lines("All orbits", self.last_download()))
            .child(chip("update", "Update", false).on_click(Self::act(cx, Self::update_orbits)));
        let about = match self.orbit_source(self.tracked).as_str() {
            "" => self.orbit_note(self.tracked),
            source if satellite.is_body() => source.to_string(),
            source => format!("{} old, {source}", self.orbit_age_words(self.tracked)),
        };
        let shown = self.sat.sources.elements;
        let mine = line().child(two_lines(satellite.name, about)).child(
            chip("elements", "Elements", shown)
                .pressed(shown)
                .on_click(cx.listener(|s, _: &gpui::ClickEvent, _, cx| {
                    s.sat.sources.elements = !s.sat.sources.elements;
                    cx.notify();
                })),
        );
        let warn = |text: String| {
            bold(text)
                .py(px(tight(6.0)))
                .whitespace_normal()
                .text_color(rgb(hue().text_strong))
        };
        let old = self.old_orbits();
        let old = (!old.is_empty()).then(|| {
            let names: Vec<&str> = old.iter().take(4).map(|i| SATELLITES[*i].name).collect();
            let more = match old.len() {
                n if n > 4 => format!(" and {} more", n - 4),
                _ => String::new(),
            };
            warn(format!("Old orbit data: {}{more}", names.join(", ")))
        });
        let problems = self.source_problems().into_iter();
        let problems = problems.map(|(name, problem)| warn(format!("{name}: {problem}")));
        let sources = |name: &'static str, picture, cx: &mut Context<Self>| {
            Self::deed(name, picture, Self::open_sources, cx)
        };
        column().child(self.sheet_head("Orbit data", cx)).child(
            column()
                .child(update)
                .child(mine)
                .when(shown, |d| {
                    d.child(self.sat_elements(self.tracked, cx).py(px(tight(8.0))))
                })
                .children(old)
                .children(problems)
                .child(sources("Sources, addresses and files", "folder", cx))
                .child(Self::deed(
                    "Remove old satellites",
                    "trash",
                    Self::ask_remove_old,
                    cx,
                ))
                .child(Self::deed(
                    "Load the list of all satellites again",
                    "loop",
                    Self::reload_catalog,
                    cx,
                ))
                .child(self.option_row("Satellites shown", lists::SHOWN, cx))
                .child(above("Groups in the list").pt(px(8.0)))
                .child(self.switch_row("Amateur", "List of amateur satellites", cx))
                .child(self.switch_row("CubeSats", orbit::CUBESATS, cx))
                .child(self.switch_row("Weather", "List of weather satellites", cx))
                .child(self.switch_row("Stations", "List of space stations", cx))
                .child(self.switch_row("Sun and moon", orbit::BODIES, cx))
                .child(
                    Self::deed("Options", "dsp", |s| s.open_settings("Satellites"), cx)
                        .border_b_0(),
                ),
        )
    }
}
