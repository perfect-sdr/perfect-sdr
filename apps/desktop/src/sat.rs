// SPDX-License-Identifier: MPL-2.0

//! More about the satellites: where the orbits come from, what is known of each satellite, tables and charts of the passes,
//! the sky at another time, other stations, the radio on the way up, alarms, and what other programs get.
//!
//! Each part has a file in `sat/`, what it shows is in `tablet/sat/`. A part lists its switches, options, texts and help
//! itself, and this file puts them together, so that the rest of the app needs to know only this one.

pub mod alarms;
pub mod axes;
pub mod feed;
pub mod lists;
pub mod maps;
pub mod paper;
pub mod shelf;
pub mod source_page;
pub mod sources;
pub mod tables;
pub mod together;
pub mod tuning;
pub mod units;

use crate::dialogs::Item;
use crate::search::Extra;
use crate::station::Station;

/// What the Satellites screen shows beside its list.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum View {
    /// The map with the pass below it.
    #[default]
    Map,
    /// Where all satellites are at the moment.
    Now,
    /// The passes of one satellite, as a table and as a chart.
    Passes,
    /// The passes of all of them, one line each.
    Schedule,
    /// When other stations see the same satellite.
    Together,
    /// What is known of each satellite: orbit, frequencies, groups.
    Details,
    /// What the transceiver gets, converters and corrections.
    Radio,
}

impl View {
    pub const ALL: [View; 7] = [
        View::Map,
        View::Now,
        View::Passes,
        View::Schedule,
        View::Together,
        View::Details,
        View::Radio,
    ];

    pub fn label(self) -> &'static str {
        match self {
            View::Map => "Map",
            View::Now => "In the sky now",
            View::Passes => "Next passes",
            View::Schedule => "Schedule",
            View::Together => "With others",
            View::Details => "Satellite data",
            View::Radio => "Radio",
        }
    }
}

#[derive(Default)]
pub struct Sat {
    pub view: View,
    pub sources: sources::Sources,
    pub lists: lists::Lists,
    pub tables: tables::Tables,
    pub maps: maps::Maps,
    pub together: together::Together,
    pub tuning: tuning::Tuning,
    pub alarms: alarms::Alarms,
    pub feed: feed::Feed,
}

/// What a part adds to the rest of the app.
pub struct Part {
    /// Name of a control and what its info button says.
    pub help: &'static [(&'static str, &'static str)],
    /// Options and what they are at the first start.
    pub options: &'static [(&'static str, &'static str)],
    /// Switches, and whether they are on at the first start.
    pub switches: &'static [(&'static str, bool)],
    /// Texts and what they are at the first start.
    pub texts: &'static [(&'static str, &'static str)],
    /// Those of the texts that are only typed for a moment and not kept.
    pub typed: &'static [&'static str],
    /// What can be chosen for one of the options.
    pub entries: fn(&str) -> Option<Vec<&'static str>>,
    /// Lines on the page Satellites of the settings.
    pub settings: fn() -> Vec<(&'static str, Item)>,
    /// What Ctrl+K finds beside that.
    pub functions: &'static [Extra],
    /// Runs all the time, with the time in seconds since 1970.
    pub follow: fn(&mut Station, f64),
}

const PARTS: [&Part; 10] = [
    &units::PART,
    &tables::PART,
    &alarms::PART,
    &maps::PART,
    &together::PART,
    &tuning::PART,
    &crate::transceiver::second::PART,
    &lists::PART,
    &sources::PART,
    &feed::PART,
];

pub fn help() -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    PARTS.into_iter().flat_map(|p| p.help)
}

pub fn options() -> impl Iterator<Item = (&'static str, &'static str)> {
    PARTS.into_iter().flat_map(|p| p.options).copied()
}

pub fn switches() -> impl Iterator<Item = &'static str> {
    PARTS.into_iter().flat_map(|p| p.switches).map(|s| s.0)
}

pub fn on_at_start() -> impl Iterator<Item = &'static str> {
    let all = PARTS.into_iter().flat_map(|p| p.switches);
    all.filter(|s| s.1).map(|s| s.0)
}

pub fn texts() -> impl Iterator<Item = (&'static str, String)> {
    let all = PARTS.into_iter().flat_map(|p| p.texts);
    all.map(|(name, text)| (*name, text.to_string()))
}

/// Whether a text is only typed for a moment.
pub fn is_typed(name: &str) -> bool {
    PARTS.into_iter().any(|p| p.typed.contains(&name))
}

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    PARTS.into_iter().find_map(|p| (p.entries)(name))
}

pub fn settings() -> Vec<(&'static str, Item)> {
    PARTS.into_iter().flat_map(|p| (p.settings)()).collect()
}

pub fn functions() -> impl Iterator<Item = &'static Extra> {
    PARTS.into_iter().flat_map(|p| p.functions)
}

impl Station {
    pub fn follow_sat(&mut self, now: f64) {
        for part in PARTS {
            (part.follow)(self, now);
        }
    }

    /// Opens one of the views of the Satellites screen.
    pub fn show_sat(&mut self, view: View) {
        self.show(crate::station::Screen::Satellites);
        self.leave_signal();
        self.sat.view = view;
        if self.phone.on {
            self.open_sat_page();
        }
    }
}
