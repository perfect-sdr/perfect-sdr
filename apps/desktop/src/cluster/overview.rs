// SPDX-License-Identifier: MPL-2.0

//! What is going on, at a look: how many spots there are on each band, the last news from the nodes, who hears the user,
//! and where the stations are on the earth.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Context, Div, SharedString, Stateful, div, px, relative, rgb};
use perfect_sdr_cluster::web::Report;
use perfect_sdr_cluster::{BANDS, Bulletin, Spot, Topic};
use perfect_sdr_orbit::Location;

use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::{raw, t};

use super::console::{ANNOUNCEMENTS, SUN, VIEW};
use super::{ALL, BAND};

/// Shows who reported the own callsign. Nothing is sent for it.
pub const HEARD: &str = "Show who hears me";

/// So many of the newest spots count, if they are not older than an hour.
const COUNTED: usize = 2000;
const LATELY: f64 = 3600.0;
/// Where something can be going on every day. Other bands are only there with spots.
const USUAL: [&str; 11] = [
    "160 m", "80 m", "40 m", "30 m", "20 m", "17 m", "15 m", "12 m", "10 m", "6 m", "2 m",
];

pub const HELP: &[(&str, &str)] = &[
    (
        "Where the action is",
        "How many stations were spotted on each band in the last hour, among the newest 2,000 spots. The filters do not count here. Press a band to see only its spots, and once more to see all.",
    ),
    (
        HEARD,
        "Lists who reported your callsign: the skimmers of the cluster, for which Skimmer spots has to be on, and the stations of PSK Reporter if you ask for them. Nothing is sent for it.",
    ),
];

type Known = ((u64, usize, String), Rc<Vec<Report>>);

#[derive(Default)]
pub struct Overview {
    /// Who hears the user, and what it was found with.
    heard: RefCell<Option<Known>>,
}

/// The numbers of a report about the sun, as far as it has them.
pub fn sun_numbers(topic: &Topic) -> Vec<(&'static str, String)> {
    let all = match topic {
        Topic::Wwv { sfi, a, k } => vec![("SFI", sfi), ("A", a), ("K", k)],
        Topic::Wcy { sfi, a, k, r, .. } => vec![("SFI", sfi), ("A", a), ("K", k), ("R", r)],
        _ => Vec::new(),
    };
    let known = all.into_iter();
    known
        .filter_map(|(name, n)| Some((name, n.as_ref()?.to_string())))
        .collect()
}

impl Station {
    /// The bands with the number of stations on them in the last hour.
    pub fn action(&self) -> Vec<(usize, usize)> {
        let counts = (self.cluster.spots).per_band(COUNTED, now() - LATELY);
        let all = counts.into_iter().enumerate();
        all.filter(|(band, count)| *count > 0 || USUAL.contains(&BANDS[*band].name))
            .collect()
    }

    /// Shows only the spots of a band, or all again.
    pub fn choose_band(&mut self, band: usize) {
        let name = BANDS[band].name;
        let same = self.option(BAND) == name;
        self.set_option(BAND, if same { ALL } else { name });
    }

    /// The bars for the bands. On a phone there is room for the busiest ones.
    pub fn action_bars(&self, high: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut bands = self.action();
        if phone() {
            let mut counts: Vec<_> = bands.iter().map(|b| b.1).collect();
            counts.sort_by(|a, b| b.cmp(a));
            let least = counts.get(7).copied().unwrap_or(0);
            bands.retain(|b| b.1 > 0 && b.1 >= least);
            bands.truncate(8);
        }
        let most = bands.iter().map(|b| b.1).max().unwrap_or(0).max(1);
        let chosen = self.option(BAND);
        let bars = bands.into_iter().map(|(band, count)| {
            let name = BANDS[band].name;
            let on = chosen == name;
            let part = count as f32 / most as f32;
            let color = if on { hue().accent } else { hue().slider };
            column()
                .id(("band bar", band))
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(2.0))
                .cursor_pointer()
                .rounded(px(4.0))
                .hover(|d| d.bg(rgb(hue().button)))
                .pressed(on)
                .named(format!("{name}, {count} spots"))
                .text_size(px(small()))
                .whitespace_nowrap()
                .child(
                    column()
                        .h(px(high))
                        .w_full()
                        .items_center()
                        .justify_end()
                        .gap(px(2.0))
                        .child(dim(count.to_string()).line_height(px(14.0)))
                        .child(
                            div()
                                .w(relative(0.6))
                                .h(px(((high - 18.0) * part).max(1.0)))
                                .rounded(px(2.0))
                                .bg(rgb(color)),
                        ),
                )
                .child(
                    div()
                        .line_height(px(16.0))
                        .when(on, |d| d.font_weight(BOLD))
                        .child(name),
                )
                .on_click(Self::act(cx, move |s| s.choose_band(band)))
        });
        row().id("action").items_end().flex_none().children(bars)
    }

    /// The newest of each kind of news from the nodes: a word for its kind, the text and the view with all of them.
    pub fn latest_news(&self) -> Vec<(&'static str, String, &'static str)> {
        let all = &self.cluster.bulletins;
        let newest = |fits: fn(&Topic) -> bool| all.iter().find(|b| fits(&b.topic));
        let clock = |b: &Bulletin| clock_at(b.time)[..5].to_string();
        let sun = |b: &Bulletin| {
            let numbers = sun_numbers(&b.topic);
            let numbers: Vec<_> = numbers.iter().map(|(n, v)| format!("{n} {v}")).collect();
            let text = format!("{} UTC  {}  {}", clock(b), numbers.join("  "), b.text);
            (b.topic.label(), text.trim_end().to_string(), SUN)
        };
        let said = newest(|t| matches!(t, Topic::Announcement { .. })).map(|b| {
            let text = format!("{}  {}: {}", clock(b), b.from, b.text);
            ("Announcement", text, ANNOUNCEMENTS)
        });
        let wwv = newest(|t| matches!(t, Topic::Wwv { .. })).map(sun);
        let wcy = newest(|t| matches!(t, Topic::Wcy { .. })).map(sun);
        [wwv, wcy, said].into_iter().flatten().collect()
    }

    /// The news in one line, or below each other on a phone.
    pub fn news_line(&self, cx: &mut Context<Self>) -> Option<Div> {
        let news = self.latest_news();
        if news.is_empty() {
            return None;
        }
        let parts = news.into_iter().map(|(kind, text, view)| {
            row()
                .id(kind)
                .min_w_0()
                .gap(px(6.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .cursor_pointer()
                .text_size(px(small()))
                .named(raw(format!("{}: {text}", t(kind))))
                .child(dim(kind).flex_none())
                .child(div().min_w_0().truncate().child(raw(text)))
                .on_click(Self::act(cx, move |s| s.set_option(VIEW, view)))
        });
        let line = if phone() { column() } else { row() };
        Some(line.flex_none().gap(px(either(4.0, 22.0))).children(parts))
    }

    /// Whether the part with the reports is open.
    pub fn shows_who_hears(&self) -> bool {
        self.is_on(HEARD) || self.asks_who_hears()
    }

    /// Everybody who reported the user, over PSK Reporter or as a skimmer, the newest first.
    pub fn hearers(&self) -> Rc<Vec<Report>> {
        let spots = &self.cluster.spots;
        let call = self.text("Callsign").trim().to_uppercase();
        let from = (spots.version(), spots.heard_by.len(), call);
        let mut known = self.cluster.overview.heard.borrow_mut();
        if let Some((_, reports)) = known.as_ref().filter(|k| k.0 == from) {
            return reports.clone();
        }
        let skimmers = match from.2.is_empty() {
            true => Vec::new(),
            false => spots.who_hears(&from.2),
        };
        let mut all: Vec<Report> = spots.heard_by.iter().cloned().chain(skimmers).collect();
        all.sort_by(|a, b| b.time.total_cmp(&a.time));
        let all = Rc::new(all);
        *known = Some((from, all.clone()));
        all
    }

    /// What can be done so that somebody is listed.
    pub fn why_nobody_hears(&self) -> &'static str {
        match () {
            _ if self.text("Callsign").trim().is_empty() => {
                "Your callsign is missing in the settings"
            }
            _ if self.is_on(super::SKIMMERS) || self.asks_who_hears() => {
                "Nobody reported you in the last minutes."
            }
            _ => "Turn on Skimmer spots or ask PSK Reporter to see who hears you.",
        }
    }

    /// The spots that fit the filters of the list, for a map of the world: latitude and longitude in degrees, color,
    /// callsign and the spot. Those of whom nobody knows where they are left out.
    // The map of the world is being made elsewhere.
    #[allow(dead_code)]
    pub fn spots_on_map(&self) -> Vec<(f64, f64, u32, SharedString, Spot)> {
        let countries = self.countries();
        let place = |spot: &Spot| {
            let own = Location::from_grid(&spot.grid).map(|l| (l.latitude, l.longitude));
            own.or_else(|| {
                let country = countries.find(&spot.call)?;
                Some((country.latitude, country.longitude))
            })
        };
        let shown = self.shown_spots().into_iter();
        shown
            .filter_map(|spot| {
                let (latitude, longitude) = place(spot)?;
                let color = self.worked(spot).color();
                let label = spot.call.clone().into();
                Some((latitude, longitude, color, label, spot.clone()))
            })
            .collect()
    }
}
