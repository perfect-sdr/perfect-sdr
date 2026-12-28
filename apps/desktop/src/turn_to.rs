// SPDX-License-Identifier: MPL-2.0

//! Turning the antenna wherever a station is seen: in the lookup, in the line of a new contact, in the logbook, on the
//! FT8 screen, in the digital modes and in the list of spots.
//!
//! The direction and the distance are shown without a rotator too, because many turn their antenna by hand.

use gpui::{Context, Div, SharedString, Stateful, px};
use perfect_sdr_entity::{Way, way};

use crate::lookup::is_call;
use crate::propagation::kilometres;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

/// What stands on the buttons for the short and the long way.
pub const LABELS: [&str; 2] = ["Turn", "Long way"];

/// Lets a button in a full line become narrower than its text.
pub fn may_shrink(button: Stateful<Div>) -> Stateful<Div> {
    button
        .flex_shrink(1.0)
        .min_w(px(wide(90.0)))
        .justify_start()
        .overflow_hidden()
}

impl Station {
    /// The short way to a station, and whether its own place is known and not only its country.
    pub fn way_to_station(&self, call: &str, grid: &str) -> Option<(Way, bool)> {
        let home = self.sky.home()?;
        let there = self.place_of_station(call, grid).ok()?;
        let place = (there.latitude, there.longitude);
        let countries = self.countries();
        let country = countries.find(&call.trim().to_uppercase());
        let exact = country.is_none_or(|c| (c.latitude, c.longitude) != place);
        Some((way((home.latitude, home.longitude), place), exact))
    }

    /// Direction and distance of a station, such as "296°, 6 200 km".
    pub fn station_way_words(&self, call: &str, grid: &str) -> Option<String> {
        let (way, exact) = self.way_to_station(call, grid)?;
        let about = if exact { "" } else { "About " };
        // 359.7° is north.
        let direction = way.bearing.round() % 360.0;
        Some(format!("{about}{direction:.0}°, {}", kilometres(way.km)))
    }

    /// Turns the antenna to a direction in which a station is, and says so.
    pub fn turn_antenna_the_way(&mut self, call: &str, bearing: f64, long: bool) {
        let done = self.turn_antenna(bearing, None);
        self.say_turned(call, long, done);
    }

    fn say_turned(&mut self, call: &str, long: bool, done: Result<(), String>) {
        match (done, long) {
            (Err(e), _) => self.say(e),
            (_, false) => self.say(format!("The antenna turns to {call}")),
            (_, true) => self.say(format!("The antenna turns the long way to {call}")),
        }
    }

    /// The button itself, with a name that says to whom it turns.
    fn turning(
        label: &'static str,
        call: &str,
        long: bool,
        turn: impl Fn(&mut Self) + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = match long {
            false => format!("Turn the antenna to {call}"),
            true => format!("Turn the antenna the long way to {call}"),
        };
        button(SharedString::from(name.clone()), label, false)
            .flex_none()
            .named(name)
            .on_click(Self::act(cx, turn))
    }

    /// One button beside a direction that is shown already, or for a line of a list.
    pub fn turn_the_way_button(
        &self,
        label: &'static str,
        call: &str,
        bearing: f64,
        long: bool,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let to = call.to_string();
        let turn = move |s: &mut Self| s.turn_antenna_the_way(&to, bearing, long);
        self.can_turn_antenna()
            .then(|| Self::turning(label, call, long, turn, cx))
    }

    /// Direction and distance with a button for each way. Nothing if no rotator is connected or the place is not known.
    pub fn turn_to_buttons(
        &self,
        call: &str,
        grid: &str,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        self.can_turn_antenna()
            .then(|| self.way_row(call, grid, cx))
            .flatten()
    }

    /// Direction and distance, and the buttons as soon as a rotator is connected.
    pub fn way_row(&self, call: &str, grid: &str, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let words = self.station_way_words(call, grid)?;
        let (way, _) = self.way_to_station(call, grid)?;
        let long = way.long().bearing;
        Some(
            row()
                .id(SharedString::from(format!("way to {call}")))
                .flex_none()
                .gap(px(tight(8.0)))
                .whitespace_nowrap()
                .child(dim(words))
                .children(self.turn_the_way_button(LABELS[0], call, way.bearing, false, cx))
                .children(self.turn_the_way_button(LABELS[1], call, long, true, cx)),
        )
    }

    /// The same with the callsign in front, where it is not beside it.
    pub fn named_way_row(
        &self,
        call: &str,
        grid: &str,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let way = self.way_row(call, grid, cx)?;
        Some(
            row()
                .id(SharedString::from(format!("station {call}")))
                .flex_none()
                .flex_wrap()
                .gap(px(tight(8.0)))
                .child(bold(call.to_string()).flex_none())
                .child(way),
        )
    }

    /// The station that is worked: the one in the line of a new contact, or in the fields of the form.
    pub fn typed_station(&self) -> Option<(String, String)> {
        let line = self.quick_line();
        let (call, grid) = match line.calls.first() {
            Some(call) => (call.clone(), line.grid),
            None => (self.text("Call").into(), self.text("Grid").into()),
        };
        let call = call.trim().to_uppercase();
        is_call(&call).then_some((call, grid))
    }

    /// For the place where a contact is typed. With a rotator its room is kept free, so that nothing moves while one
    /// types.
    pub fn typed_turn_row(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let station = self.typed_station();
        let buttons = station.and_then(|(call, grid)| self.turn_to_buttons(&call, &grid, cx));
        self.can_turn_antenna().then(|| {
            row()
                .id("turn to the typed one")
                .flex_none()
                .h(px(tap(27.0)))
                .overflow_hidden()
                .children(buttons)
        })
    }

    /// Where the stations are that are worked and chosen on the FT8 screen.
    pub fn ft8_ways(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let stations = self.ft8_partners().into_iter();
        stations
            .filter_map(|(call, grid)| self.named_way_row(&call, &grid, cx))
            .collect()
    }
}
