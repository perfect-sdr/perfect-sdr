// SPDX-License-Identifier: MPL-2.0

//! The satellites: what is overhead and what comes next, a page for each of them, the map, and QO-100, which stands still.

use std::sync::Arc;

use gpui::{
    AnyElement, Context, Div, SharedString, Stateful, TextAlign, div, px, relative, rgb,
    uniform_list,
};

use super::Page;
use super::kit::*;
use crate::catalog::{self, Entry, Only};
use crate::draw::drawing;
use crate::orbit::{self, Outlook, Pass, SATELLITES};
use crate::passes;
use crate::qo100;
use crate::reader::Rows;
use crate::sat::maps::{AFTER, AT, BEFORE, BODIES, LABELS, PICTURE, scene};
use crate::sat::tables::{CHART, CURVE, SWAP, ground, heading};
use crate::sat::{View, together};
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;
use crate::windows::{Inside, Module};
use crate::words::prelude::*;

/// What is overhead now, and its way.
fn glow() -> u32 {
    theme().radios[0]
}

/// How long it takes, in words.
fn span(seconds: f64) -> String {
    let minutes = (seconds / 60.0).ceil().max(1.0) as u64;
    match minutes {
        0..=99 => format!("{minutes} min"),
        _ => format!("{} h", (minutes as f64 / 60.0).round()),
    }
}

/// Passes in the list until somebody wants to see more, so that what is below them stays in reach.
const NEXT: usize = 6;
/// Height of a line in the list of all satellites.
const LINE: f32 = 62.0;
/// So many degrees are shown on the map until somebody changes it.
const WIDE: f32 = 78.0;

impl Station {
    fn qo100_index() -> Option<usize> {
        (0..SATELLITES.len()).find(|i| qo100::is_it(*i))
    }

    pub fn open_satellite(&mut self, satellite: usize) {
        self.track(satellite);
        self.open_page(Page::Satellite);
    }

    /// Tunes to a channel and shows what is heard there.
    pub fn hear_satellite(&mut self, satellite: usize, channel: usize) {
        if !self.has_receiver() {
            return;
        }
        self.track(satellite);
        let Some(channel) = SATELLITES[satellite].channels.get(channel) else {
            return;
        };
        let hz = self.at_receiver(channel.down);
        self.jump_with(hz, channel.receive_mode());
        self.show_with_receiver(Screen::Receive);
    }

    pub fn sky_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let now = now();
        let passes = self.passes_shown();
        let (up, next): (Vec<&Pass>, Vec<&Pass>) = passes.into_iter().partition(|p| p.rise <= now);
        let title = self.large_title(
            "Satellites",
            [
                chip("map", "Map", false)
                    .on_click(Self::act(cx, |s| s.open_page(Page::SatelliteMap))),
                chip("options", "Options", false)
                    .on_click(Self::act(cx, |s| s.open_page(Page::SkyOptions))),
            ],
            cx,
        );
        let mut content: Vec<AnyElement> = Vec::new();
        for pass in &up {
            let index = pass.satellite;
            content.push(
                card()
                    .id(("overhead", index))
                    .mb(px(8.0))
                    .border_1()
                    .border_color(rgb(glow()))
                    .cursor_pointer()
                    .child(
                        row()
                            .gap(px(10.0))
                            .child(
                                column()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(2.0))
                                    .child(bold(pass.satellite().name).text_size(px(18.0)))
                                    .child(div().text_color(rgb(glow())).child(format!(
                                        "Overhead now, {} left",
                                        span(pass.set - now)
                                    ))),
                            )
                            .child(
                                chip("listen", "Listen", false)
                                    .on_click(Self::act(cx, move |s| s.hear_satellite(index, 0))),
                            ),
                    )
                    .on_click(Self::act(cx, move |s| s.open_satellite(index)))
                    .into_any_element(),
            );
        }
        if up.is_empty() && next.is_empty() {
            let (text, action) = self.why_no_pass();
            content.push(
                column()
                    .items_start()
                    .gap(px(4.0))
                    .child(remark(text))
                    .children(action.map(|(name, run)| {
                        chip(name, name, MAIN)
                            .ml(px(SIDES))
                            .on_click(Self::act(cx, run))
                    }))
                    .into_any_element(),
            );
        }
        if !next.is_empty() {
            content.push(caption(format!("Next passes, {}", self.sat_zone())).into_any_element());
        }
        let first = match self.phone.all_passes {
            true => next.len(),
            false => NEXT,
        };
        content.extend(next.iter().take(first).map(|p| {
            let (index, records) = (p.satellite, self.will_record(p));
            entry(("pass", p.number))
                .child(two_lines(
                    p.satellite().name,
                    format!(
                        "{}, up to {:.0}°, {}",
                        self.sat_minute(p.rise),
                        p.highest,
                        span(p.set - p.rise)
                    ),
                ))
                .children(records.then(|| {
                    div()
                        .flex_none()
                        .size(px(9.0))
                        .rounded(px(4.5))
                        .bg(rgb(hue().transmit))
                }))
                .child(more(format!("in {}", span(p.rise - now))))
                .on_click(Self::act(cx, move |s| s.open_satellite(index)))
                .into_any_element()
        }));
        if next.len() > first {
            let words = format!("Show all {} passes", next.len());
            content.push(
                entry("all passes")
                    .child(words)
                    .on_click(Self::act(cx, |s| s.phone.all_passes = true))
                    .into_any_element(),
            );
        }
        if let Some(index) = Self::qo100_index() {
            let place = self.sky.home().map(|h| qo100::dish(&h));
            let about = match place {
                None => "Enter your grid locator to see where it stands".into(),
                Some(to) if to.elevation <= 0.0 => "Below your horizon".to_string(),
                Some(to) => format!("Azimuth {:.1}°, elevation {:.1}°", to.azimuth, to.elevation),
            };
            content.push(caption("Always there").into_any_element());
            content.push(
                entry("qo100")
                    .child(two_lines("QO-100", about))
                    .child(more(""))
                    .on_click(Self::act(cx, move |s| s.open_satellite(index)))
                    .into_any_element(),
            );
        }
        content.push(caption("More").into_any_element());
        content.push(self.alarm_entry(cx));
        content.push(
            entry("all satellites")
                .child(two_lines(
                    "All satellites",
                    "Find one and make it a favorite",
                ))
                .child(more(""))
                .on_click(Self::act(cx, |s| s.open_page(Page::SkyAll)))
                .into_any_element(),
        );
        if self.has_module(Screen::Weather) {
            content.push(
                entry("weather pictures")
                    .child(two_lines(
                        "Weather pictures",
                        "What the weather satellites send, in Digital",
                    ))
                    .child(more(""))
                    .on_click(Self::act(cx, |s| s.show(Screen::Weather)))
                    .into_any_element(),
            );
        }
        for view in View::ALL.into_iter().filter(|v| *v != View::Map) {
            content.push(
                entry(view.label())
                    .child(div().flex_1().child(view.label()))
                    .child(more(""))
                    .on_click(Self::act(cx, move |s| {
                        s.sat.view = view;
                        s.open_sat_page();
                    }))
                    .into_any_element(),
            );
        }
        self.rolls("satellites", title, content, cx)
    }

    /// The way to the alarms.
    fn alarm_entry(&self, cx: &mut Context<Self>) -> AnyElement {
        entry("alarms")
            .child(div().flex_1().child("Alarms"))
            .child(more(""))
            .on_click(Self::act(cx, Self::open_alarm_page))
            .into_any_element()
    }

    pub fn open_alarm_page(&mut self) {
        self.open_page(Page::SkyAlarms);
    }

    /// Alarms before a pass, and what is said aloud.
    pub(super) fn sky_alarms(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Alarms", None, cx);
        let list = self.alarm_list(cx).px(px(SIDES)).into_any_element();
        self.rolls("alarms", title, vec![list], cx)
    }

    pub fn open_sat_page(&mut self) {
        match self.sat.view {
            View::Map => self.open_page(Page::SatelliteMap),
            _ => self.open_page(Page::SkyView),
        }
    }

    /// One of the views that larger screens have beside the map.
    pub(super) fn sky_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title(self.sat.view.label(), None, cx);
        let view = self.sat_view(cx);
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(view.px(px(10.0)).pb(px(8.0)))
            .into_any_element()
    }

    /// Whether the list of all satellites is open, for which it has to be loaded.
    pub fn lists_all_satellites(&self) -> bool {
        self.phone.on && self.phone.page == Page::SkyAll
    }

    pub fn open_all_satellites(&mut self) {
        self.show(Screen::Satellites);
        self.open_page(Page::SkyAll);
    }

    /// Every satellite that sends something, to look at one or to make it a favorite.
    pub fn sky_all(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("All satellites", None, cx);
        let only = [
            (Only::All, "All"),
            (Only::Talk, "RX+TX"),
            (Only::Pictures, "SSTV"),
            (Only::Weather, "Weather"),
            (Only::Fixed, "Fixed"),
        ]
        .map(|(only, name)| {
            chip(name, name, self.phone.only == only)
                .on_click(Self::act(cx, move |s| s.phone.only = only))
        });
        let found = self.all_satellites(self.text(catalog::FIND).trim(), self.phone.only);
        let note = self.catalog_note(found.len());
        let list = Rows::of("all satellites", found.len());
        let handle = list.scroll();
        let rows = uniform_list(
            "all satellites",
            found.len(),
            cx.processor(
                move |this: &mut Self, range: std::ops::Range<usize>, _, cx| {
                    list.lines(&found, range, |_, line| this.any_satellite(line, cx))
                },
            ),
        )
        .track_scroll(&handle);
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(self.typing_line("Name or number", catalog::FIND, "Such as AO-91", cx))
            .child(strip("only satellites", only))
            .child(remark(note))
            .child(rows.flex_1().min_h_0())
            .into_any_element()
    }

    fn any_satellite(&self, it: &Arc<Entry>, cx: &mut Context<Self>) -> AnyElement {
        let (open, star) = (it.clone(), it.clone());
        let (picture, color) = match self.is_favorite(it.number) {
            true => ("starred", glow()),
            false => ("star", hue().text_dim),
        };
        entry(("any satellite", it.number as usize))
            .h(px(LINE))
            .child(two_lines(it.name.clone(), it.about()))
            .child(
                row()
                    .id("star")
                    .flex_none()
                    .justify_center()
                    .size(px(HIGH))
                    .child(icon(picture, 21.0, color))
                    .named("Favorite")
                    .pressed(self.is_favorite(it.number))
                    .on_click(cx.listener(move |s, _: &gpui::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        s.star_entry(&star);
                        cx.notify();
                    })),
            )
            .on_click(Self::act(cx, move |s| {
                s.editing = None;
                s.open_entry(&open);
                s.open_page(Page::Satellite);
            }))
            .into_any_element()
    }

    /// Everything about one satellite.
    pub fn satellite_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        if self.shows_qo100() {
            return self.qo100_page(area, cx);
        }
        let index = self.tracked;
        let satellite = &SATELLITES[index];
        let now = now();
        let map = flat("map", "Map").on_click(Self::act(cx, |s| s.open_page(Page::SatelliteMap)));
        let title = self.small_title(satellite.name, Some(map), cx);
        let mut content = vec![self.sky_card(cx).into_any_element()];
        if let Some(pass) = self.pass_in_view().filter(|_| self.is_on(CHART)) {
            let chart = self.chart_card(&pass, 250.0, cx);
            content.push(chart.mt(px(8.0)).into_any_element());
        }
        content.push(caption("Frequencies").into_any_element());
        let up = self.sky.is_up(index, now);
        let view = self.sky.view(index, now).filter(|_| up);
        content.extend(satellite.channels.iter().enumerate().map(|(i, c)| {
            let mode = c.receive_mode().label();
            let mut about = c.name.to_string();
            if let Some(view) = view {
                let shift = view.doppler(c.down) * 1e3;
                about += &format!(", now {shift:+.1} kHz").replace('-', "\u{2212}");
            }
            if !c.up.is_empty() && c.up.starts_with(|c: char| c.is_ascii_digit()) {
                about += &format!(". Send on {}", c.up);
            }
            let about = c.with_tones(about);
            entry(("channel", i))
                .child(two_lines(format!("{} {mode}", mhz(c.down * 1e6)), about))
                .child(
                    chip(("hear", i), "Listen", false)
                        .on_click(Self::act(cx, move |s| s.hear_satellite(index, i))),
                )
                .into_any_element()
        }));
        content.push(self.deed_line("Edit the frequencies", "", cx, Self::edit_frequencies));
        if crate::handheld::satellites().contains(&SATELLITES[index].name) {
            content.push(self.deed_line("Put into handheld", "", cx, |s| {
                s.pass_to_handheld(s.tracked)
            }));
        }
        content.push(self.switch_line("Follow Doppler", "Doppler", cx));
        if let Some(hz) = self.send_frequency().filter(|_| self.is_on("Follow send")) {
            let value = format!("{:.4} MHz", hz / 1e6);
            content.push(self.fact_line("Send on", "Send frequency", value, cx));
        }
        content.push(caption("This and later passes").into_any_element());
        content.push(self.switch_line("Record every pass", passes::EVERY, cx));
        content.push(self.option_line("Remind me before a pass", passes::REMIND, cx));
        content.push(self.alarm_entry(cx));
        let later: Vec<String> = self
            .sky
            .passes(now)
            .filter(|p| p.satellite == index && p.rise > now)
            .take(2)
            .map(|p| self.sat_moment(p.rise))
            .collect();
        content.push(match later.is_empty() {
            true => remark("No later pass is known.").into_any_element(),
            false => self.page_line("Later passes", later.join(", "), Page::Passes, cx),
        });
        content.push(remark(format!("{}.", self.orbit_note(index))).into_any_element());
        content.extend(
            self.orbit_warning(index)
                .map(|w| remark(w).into_any_element()),
        );
        self.rolls("satellite", title, content, cx)
    }

    /// Where the satellite is in the sky, and where the pass leads it.
    fn sky_card(&self, _cx: &mut Context<Self>) -> Div {
        let (index, now) = (self.tracked, now());
        let view = self.sky.view(index, now);
        let up = view.is_some_and(|v| v.elevation > 0.0);
        let pass = match self.sky.outlook(index, now) {
            Outlook::Pass(pass) => Some(pass),
            _ => None,
        };
        let way = |from: f64, to: f64| -> Vec<(f32, f32)> {
            (0..=40)
                .filter_map(|i| {
                    let view = self.sky.view(index, from + (to - from) * i as f64 / 40.0)?;
                    Some(orbit::sky(&view, 74.0, 90.0))
                })
                .collect()
        };
        let whole = pass.map_or(Vec::new(), |p| way(p.rise, p.set));
        let dot = view.filter(|_| up).map(|v| orbit::sky(&v, 74.0, 90.0));
        let bodies = self.sky_bodies(now);
        let plot = drawing(180.0, move |b| {
            let middle = (90.0, 90.0);
            for radius in [25.0, 49.0, 74.0] {
                b.circle(middle, radius, Some(1.0), rgb(hue().mark));
            }
            b.shape(&[(90.0, 16.0), (90.0, 164.0)], Some(1.0), rgb(hue().line));
            b.shape(&[(16.0, 90.0), (164.0, 90.0)], Some(1.0), rgb(hue().line));
            for (sun, at) in bodies {
                scene::body(b, sun, at, 6.0);
            }
            b.shape(&whole, Some(2.2), rgb(glow()));
            if let Some(dot) = dot {
                b.circle(dot, 6.5, None, rgb(glow()));
            }
            for (name, x, y) in [
                ("N", 90.0, 12.0),
                ("E", 172.0, 95.0),
                ("S", 90.0, 178.0),
                ("W", 8.0, 95.0),
            ] {
                b.text(name, (x, y), 12.0, TextAlign::Center, hue().text_dim, None);
            }
        });
        let headline = match self.sky.outlook(index, now) {
            Outlook::NoData => "No orbit data yet".to_string(),
            Outlook::NoLocation => "Enter your grid locator in the settings".into(),
            Outlook::Fixed(true) => "Always in view".into(),
            Outlook::Fixed(false) => "Never in view".into(),
            Outlook::Never => "No pass in ten days".into(),
            Outlook::Pass(p) if p.rise <= now => format!("{} left", span(p.set - now)),
            Outlook::Pass(p) => format!("Rises in {}", span(p.rise - now)),
        };
        let mut facts: Vec<String> = Vec::new();
        if let Some(p) = pass {
            let time = format!(" at {}", self.sat_minute(p.top));
            facts.push(format!(
                "{} to {} {}",
                self.sat_moment(p.rise),
                self.sat_minute(p.set),
                self.sat_zone()
            ));
            facts.push(format!("Highest {:.0}°{time}", p.highest));
        }
        if let Some(view) = view.filter(|_| up) {
            facts.push(format!("Azimuth {:.0}°", view.azimuth));
            facts.push(format!("Elevation {:.0}°", view.elevation));
            facts.push(format!("{} away", self.sat_far(view.distance)));
            facts.push(self.sat_speed(view.speed).replace('-', "\u{2212}"));
        } else if let Some(p) = pass {
            let side = |time: f64| {
                let view = self.sky.view(index, time);
                view.map_or("", |v| orbit::compass(v.azimuth))
            };
            facts.push(format!("From {} to {}", side(p.rise), side(p.set)));
        }
        if let Some(at) = self.sky.at(index, now) {
            let still = self.sky.orbit(index).is_some_and(|o| o.stationary);
            facts.push(match still {
                true => format!("Over {}", ground(&at)),
                false => format!(
                    "Flies {}, over {}",
                    heading(&at).to_lowercase(),
                    ground(&at)
                ),
            });
        }
        card().child(
            row()
                .gap(px(16.0))
                .child(div().flex_none().size(px(152.0)).child(plot))
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.0))
                        .child(bold(headline).text_size(px(18.0)).line_height(px(24.0)))
                        .children(
                            facts
                                .into_iter()
                                .map(|f| div().text_color(rgb(hue().text_soft)).child(f)),
                        ),
                ),
        )
    }

    /// The coming passes of one satellite. Each can be recorded.
    pub fn passes_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (index, now) = (self.tracked, now());
        let title = self.small_title("Passes", None, cx);
        let mut day = String::new();
        let mut content = Vec::new();
        let passes: Vec<&Pass> = self
            .sky
            .passes(now)
            .filter(|p| p.satellite == index)
            .collect();
        for p in passes {
            let (number, records) = (p.number, self.will_record(p));
            if self.sat_date(p.rise) != day {
                day = self.sat_date(p.rise);
                content.push(caption(format!("{day}, {}", self.sat_zone())).into_any_element());
            }
            content.push(
                entry(("later", number))
                    .child(two_lines(
                        format!("{} to {}", self.sat_minute(p.rise), self.sat_minute(p.set)),
                        format!("Up to {:.0}°", p.highest),
                    ))
                    .child(dim("Record").flex_none())
                    .role(Role::Switch)
                    .pressed(records)
                    .child(toggle(records))
                    .on_click(Self::act(cx, move |s| s.toggle_pass(number)))
                    .into_any_element(),
            );
        }
        self.rolls("passes", title, content, cx)
    }

    /// Which passes are listed, what the radio does by itself, and what the map shows.
    pub fn sky_options(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Options", None, cx);
        let content = vec![
            caption("Passes in the list").into_any_element(),
            self.option_line("Hours ahead", "Hours ahead", cx),
            self.option_line("Lowest pass", "Lowest pass", cx),
            self.option_line("Satellites", "Satellites shown", cx),
            self.deed_line("Groups of satellites", "", cx, |s| {
                s.show_sat(View::Details);
                s.sat.lists.open = true;
            }),
            self.switch_line("Amateur satellites", "List of amateur satellites", cx),
            self.switch_line("CubeSats", "List of CubeSats", cx),
            self.switch_line("Weather satellites", "List of weather satellites", cx),
            self.switch_line("Space stations", "List of space stations", cx),
            caption("The radio follows").into_any_element(),
            self.switch_line("Doppler", "Doppler", cx),
            self.switch_line("Receive frequency", "Follow receive", cx),
            self.switch_line("Send frequency", "Follow send", cx),
            self.deed_line("Transceiver and converters", "", cx, |s| {
                s.show_sat(View::Radio)
            }),
            caption("Recording").into_any_element(),
            self.switch_line("Record every pass", passes::EVERY, cx),
            self.option_line("Record as", passes::RECORD_AS, cx),
            self.option_line("Remind me before a pass", passes::REMIND, cx),
            caption("On the map").into_any_element(),
            self.switch_line("Footprint", "Footprint", cx),
            self.switch_line("Names", "Names", cx),
            self.switch_line("Night", "Night", cx),
            self.switch_line("Sun and moon", BODIES, cx),
            self.switch_line("Other stations", together::SHOWN, cx),
            self.option_line(LABELS, LABELS, cx),
            self.option_line("Track before", BEFORE, cx),
            self.option_line("Track after", AFTER, cx),
            self.option_line("Picture", PICTURE, cx),
            caption("Satellites with their track").into_any_element(),
            self.drawn_chips(cx),
            caption("Chart of a pass").into_any_element(),
            self.switch_line(CHART, CHART, cx),
            self.option_line(CURVE, CURVE, cx),
            self.switch_line(SWAP, SWAP, cx),
            caption("Data").into_any_element(),
            self.deed_line("Update the orbit data", "", cx, |s| s.update_orbits()),
            self.deed_line("Orbit sources", "", cx, Self::open_sources),
            self.deed_line(
                "My location",
                self.text("Grid locator").to_string(),
                cx,
                |s| s.open_settings("Station"),
            ),
            self.deed_line("More settings", "", cx, |s| s.open_settings("Satellites")),
        ];
        self.rolls("sky options", title, content, cx)
    }

    /// Which satellites are drawn with their track beside the followed one.
    fn drawn_chips(&self, cx: &mut Context<Self>) -> AnyElement {
        let chosen = self.plotted_too();
        let mut all = self.satellites_wanted();
        for i in &chosen {
            if !all.contains(i) {
                all.push(*i);
            }
        }
        all.retain(|i| *i != self.tracked);
        let chips = all.into_iter().map(|i| {
            chip(("drawn", i), SATELLITES[i].name, chosen.contains(&i))
                .on_click(Self::act(cx, move |s| s.plot_or_not(i)))
        });
        row()
            .flex_wrap()
            .gap(px(8.0))
            .px(px(SIDES))
            .py(px(8.0))
            .children(chips.collect::<Vec<_>>())
            .into_any_element()
    }

    /// The whole earth. What is chosen above is followed below.
    pub fn satellite_map(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (now, index) = (self.sky_time(), self.tracked);
        let plotted = self.plotted();
        let scene = self.sat_scene(&plotted, now, glow());
        let legend = self.map_legend(&plotted, glow());
        let (dot, home) = (scene.dot(), scene.home());
        let mut all = self.satellites_wanted();
        all.extend(plotted);
        all.sort_unstable();
        all.dedup();
        let places = all.into_iter().filter_map(|i| {
            let at = self.sky.at(i, now)?;
            Some((i, orbit::spot(at.latitude, at.longitude)))
        });
        let places: Vec<(usize, (f32, f32))> = places.collect();
        let paint = move |b: &mut crate::draw::Brush| scene.paint(b);
        let middle = dot.or(home);
        let usual = (middle.unwrap_or((180.0, 60.0)), WIDE);
        let map = self
            .globe_view(usual, places, |s, i| s.track(i), paint, cx)
            // Below the chips.
            .children(legend.map(|l| {
                l.left(px(12.0)).top(px(match self.has_time_bar() {
                    true => 214.0,
                    false => 58.0,
                }))
            }));
        let chips = self
            .satellites_wanted()
            .into_iter()
            .chain(Self::qo100_index())
            .fold(Vec::new(), |mut all: Vec<usize>, i| {
                if !all.contains(&i) {
                    all.push(i);
                }
                all
            })
            .into_iter()
            .map(|i| {
                chip(("satellite", i), SATELLITES[i].name, i == index).on_click(Self::act(
                    cx,
                    move |s| {
                        s.track(i);
                        s.center_globe();
                    },
                ))
            })
            .collect();
        let view = self.sky.view(index, now);
        let (name, elevation) = (SATELLITES[index].name, view.map(|v| v.elevation));
        let headline = match elevation {
            Some(e) if e > 0.0 => format!("{name}, elevation {e:.0}°"),
            _ => name.to_string(),
        };
        let away = view.map_or(String::new(), |v| {
            format!(", {} away", self.sat_far(v.distance))
        });
        let about = match self.sky.outlook(index, now) {
            Outlook::NoData => "No orbit data yet".to_string(),
            Outlook::NoLocation => "Enter your grid locator in the settings".into(),
            Outlook::Fixed(true) => format!("Always in view{away}"),
            Outlook::Fixed(false) => "Never in view".into(),
            _ => match self.pass_at(index, now) {
                None => "No pass in ten days".into(),
                Some(p) if p.rise <= now => format!("Sets at {}{away}", self.sat_minute(p.set)),
                Some(p) => format!("Rises at {}{away}", self.sat_moment(p.rise)),
            },
        };
        let open = |s: &mut Self| s.open_page(Page::Satellite);
        let night = self.is_on("Night");
        let elsewhen = self.is_sky_elsewhen();
        let buttons = vec![
            chip_icon("sky time", "clock", elsewhen)
                .named(AT)
                .on_click(Self::act(cx, |s| s.sat.maps.open = !s.sat.maps.open)),
            chip_icon("night", "moon", night).on_click(Self::act(cx, |s| s.toggle("Night"))),
        ];
        let bar = self.has_time_bar().then(|| {
            div()
                .absolute()
                .left(px(10.0))
                .right(px(10.0))
                .top(px(58.0))
                .child(self.time_buttons(cx).occlude().shadow_md())
        });
        let page = self.map_page(map, chips, buttons, (headline, about), "Details", open, cx);
        column()
            .relative()
            .flex_1()
            .min_h_0()
            .child(page)
            .children(bar)
            .into_any_element()
    }

    /// A map with chips above it, buttons at the right, and at the bottom what is chosen.
    #[allow(clippy::too_many_arguments)]
    pub fn map_page(
        &self,
        map: Stateful<Div>,
        chips: Vec<Stateful<Div>>,
        buttons: Vec<Stateful<Div>>,
        (headline, about): (String, String),
        open: &'static str,
        run: fn(&mut Self),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let back = chip_icon("map back", "before", false).on_click(Self::act(cx, Self::go_back));
        let center =
            chip_icon("center", "center", false).on_click(Self::act(cx, Self::center_globe));
        let size = px(HIGH);
        let buttons = buttons
            .into_iter()
            .chain([center])
            .map(|b| b.w(size).shadow_md().child(Self::stays(cx)))
            .collect::<Vec<_>>();
        column()
            .flex_1()
            .min_h_0()
            .child(
                map.child(
                    row()
                        .absolute()
                        .top(px(4.0))
                        .left_0()
                        .w_full()
                        .pl(px(12.0))
                        .child(back.w(size).child(Self::stays(cx)))
                        .child(strip("map chips", chips).flex_1().min_w_0()),
                )
                .child(
                    column()
                        .absolute()
                        .bottom(px(12.0))
                        .left_0()
                        .w_full()
                        .gap(px(10.0))
                        .child(
                            column()
                                .items_end()
                                .px(px(12.0))
                                .gap(px(8.0))
                                .children(buttons),
                        )
                        .child(
                            card().occlude().shadow_md().child(
                                row()
                                    .relative()
                                    .child(Self::stays(cx))
                                    .gap(px(10.0))
                                    .child(two_lines(headline, about))
                                    .child(chip("open", open, false).on_click(Self::act(cx, run))),
                            ),
                        ),
                ),
            )
            .into_any_element()
    }

    /// The transponder: what is received on top, below it what one needs every day.
    fn qo100_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let dish = flat("dish", "Dish").on_click(Self::act(cx, |s| s.open_page(Page::Dish)));
        let title = self.small_title("QO-100", Some(dish), cx);
        if self.qo100_downlink().is_none() {
            let words = match self.receiver() {
                None => "Connect a radio with a converter (LNB) at the dish first.".to_string(),
                Some(_) => format!(
                    "Your receiver is somewhere else. A converter (LNB) at the dish brings QO-100 to {:.3} MHz at the radio.",
                    (qo100::BEACON - self.converter()) / 1e6
                ),
            };
            let go: (&str, fn(&mut Self)) = match self.receiver() {
                None => ("Add a radio", |s| s.dialog = Some(Dialog::Radios)),
                Some(_) => ("Listen to QO-100", Self::open_qo100),
            };
            let content = vec![
                remark(words).text_color(rgb(hue().text)).into_any_element(),
                row()
                    .px(px(SIDES))
                    .child(chip("go", go.0, MAIN).on_click(Self::act(cx, go.1)))
                    .into_any_element(),
                caption("Setup").into_any_element(),
                self.deed_line(
                    "Converter (LNB)",
                    format!("{} MHz", self.converter() / 1e6),
                    cx,
                    |s| s.open_settings("Satellites"),
                ),
                self.page_line("Dish", "", Page::Dish, cx),
            ];
            return self.rolls("qo100", title, content, cx);
        }
        let lies = area.0 > area.1;
        let width = if lies { area.0 / 2.0 } else { area.0 };
        // Eleven digits, and the three spaces between their groups.
        let scale = ((width - 2.0 * SIDES) / 288.0).clamp(0.8, 1.35);
        let inside = Inside {
            module: Module::CloseUp,
            bare: true,
        };
        let height = (area.1 * 0.36).max(180.0);
        let picture = self.within_area(inside, (width, height), |s| s.close_up(cx));
        let picture = row()
            .items_stretch()
            .flex_none()
            .when(!lies, |d| d.h(px(height)))
            .when(lies, |d| d.flex_1().min_h_0())
            .child(picture);
        let above =
            column()
                .flex_none()
                .px(px(SIDES))
                .child(self.digits(self.selected(), scale, cx));
        let mut lines = vec![
            strip(
                "places",
                self.qo100_places(cx).into_iter().map(|b| {
                    b.flex_none()
                        .h(px(HIGH - 2.0))
                        .px(px(14.0))
                        .rounded(px(10.0))
                }),
            )
            .into_any_element(),
            self.switch_line("Beacon lock", qo100::LOCK, cx),
        ];
        let level = self.selected_report().and_then(|r| r.beacon_db);
        lines.push(self.page_line(
            "Beacon above noise",
            level.map_or("Not heard".into(), |l| format!("{l:.0} dB")),
            Page::Beacon,
            cx,
        ));
        let own = self
            .own_uplink()
            .map_or(String::new(), |hz| format!("{} MHz", mhz(hz)));
        lines.push(self.page_line("You send on", own, Page::Talk, cx));
        lines.push(self.switch_line("Link send to receive", "Link send", cx));
        lines.push(self.switch_line("Beacon level in the picture", "Beacon level", cx));
        lines.push(self.switch_line("Band plan in the picture", "Band plan", cx));
        let list = self.scrolls(
            "qo100 lines",
            column()
                .id("qo100 lines")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .children(lines),
            cx,
        );
        if lies {
            return column()
                .flex_1()
                .min_h_0()
                .child(title)
                .child(
                    row()
                        .items_stretch()
                        .flex_1()
                        .min_h_0()
                        .child(
                            column()
                                .w(relative(0.5))
                                .min_h_0()
                                .child(above)
                                .child(picture),
                        )
                        .child(column().w(relative(0.5)).min_h_0().child(list)),
                )
                .into_any_element();
        }
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(above)
            .child(picture)
            .child(list)
            .into_any_element()
    }

    /// Dish, beacon and the way to talk have a page each, with what a larger screen shows in a part of the window.
    pub fn qo100_part(
        &mut self,
        name: &'static str,
        module: Module,
        area: (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = self.small_title(SharedString::from(name), None, cx);
        let part = self.part_page(module, (area.0, area.1 - 50.0), cx);
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(part)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::span;

    #[test]
    fn says_how_long_it_takes() {
        assert_eq!(span(10.0), "1 min");
        assert_eq!(span(22.0 * 60.0), "22 min");
        assert_eq!(span(3.1 * 3600.0), "3 h");
    }
}
