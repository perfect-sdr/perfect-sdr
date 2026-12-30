// SPDX-License-Identifier: MPL-2.0

//! The Stations screen: the remote stations on the left, and the chosen one with everything its owner looks after on the
//! right. A phone shows the one or the other.

use gpui::{AnyElement, Context, Div, px, rgb};
use perfect_sdr_engine::{full_address, is_remote};

use crate::manage::Part;
use crate::phone::kit::two_lines;
use crate::public_view::Managed;
use crate::remote::{ADDRESS, station_of};
use crate::remote_page::Known;
use crate::station::*;
use crate::theme::*;
use crate::together::told_radio;
use crate::words::prelude::*;
use crate::words::raw;

/// What a station without a name of its own is called: like its computer, or by its address.
pub fn station_title(name: &str, address: &str) -> String {
    let name = name.trim();
    if !name.is_empty() && name != perfect_sdr_remote::UNNAMED {
        return name.into();
    }
    let place = address.trim_start_matches("station://");
    let host = place.rsplit_once(':').map_or(place, |p| p.0);
    let is_number = host.starts_with('[') || host.parse::<std::net::IpAddr>().is_ok();
    match is_number {
        true => format!("{} {host}", crate::words::t("Station")),
        false => host.split('.').next().unwrap_or(host).into(),
    }
}

impl Station {
    /// Whether the screen can be seen now.
    pub fn sees_stations(&self) -> bool {
        self.screen == Screen::Stations && self.opened().is_none()
    }

    /// Opens the screen with the station that was open last, or the first one.
    pub fn show_stations(&mut self) {
        self.dialog = None;
        self.tablet.sheet = None;
        self.show(Screen::Stations);
        self.manage.adds = false;
        self.tablet.station_new = false;
        self.choose_first_station();
    }

    /// Nobody has to choose what there is only one of. Runs with every refresh, because stations are found later.
    pub fn choose_first_station(&mut self) {
        if self.manage.adds || !self.sees_stations() {
            return;
        }
        let known = self.known_stations();
        let is_open = |k: &Known| k.is_saved && self.manage.open.as_ref() == Some(&k.address);
        if known.iter().any(is_open) {
            return;
        }
        self.manage.open = None;
        // Only a phone enters the first one by itself; elsewhere all stations are shown as cards first.
        if let Some(first) = known.iter().find(|k| k.is_saved && self.phone.on) {
            self.open_station(&first.address);
        } else if let Some(first) = known.first() {
            if self.text(ADDRESS).is_empty() {
                self.texts.insert(ADDRESS, first.address.clone());
            }
        }
    }

    /// Opens the form for a new one, with the address if it was found.
    pub fn show_new_station(&mut self, address: &str) {
        self.dialog = None;
        self.tablet.sheet = None;
        self.show(Screen::Stations);
        self.manage.open = None;
        self.manage.adds = true;
        self.tablet.station_new = true;
        self.choose_remote(address);
        if address.is_empty() {
            // The questions of the guide come first.
            self.editing = None;
        }
    }

    /// Goes on with a station that was found: with its password if that is known, otherwise it is asked for.
    pub fn take_station(&mut self, address: &str) {
        match self.distant.passwords.contains_key(&station_of(address)) {
            true => self.use_station(address),
            false => self.show_new_station(address),
        }
    }

    pub fn connect_new_station(&mut self) {
        self.connect_remote();
        let typed = self.text(ADDRESS).trim().to_string();
        let mut all = self.places().into_iter();
        let is_it = |place: &String| {
            station_of(place) == station_of(&typed) || place.ends_with(&format!("//{typed}"))
        };
        let new = all.find(|(place, _)| is_it(place) || place.contains(&format!("//{typed}:")));
        if let (false, Some((address, _))) = (typed.is_empty(), new) {
            self.open_station(&address);
        }
    }

    /// Stations of this network that are not in use, for the pages where a radio is chosen.
    pub fn offered_stations(&self) -> Vec<Known> {
        let used = |address: &str| {
            let mut radios = self.radios.iter().map(|r| self.address(r.device));
            radios.any(|a| is_remote(a) && station_of(&full_address(a)) == station_of(address))
        };
        let all = self.known_stations().into_iter();
        all.filter(|k| k.is_found && !used(&k.address)).collect()
    }

    /// What a station shows of itself: its name, its radios, and its state with the color of it.
    pub fn station_told(&self, known: &Known) -> (String, String, u32, String) {
        let address = &known.address;
        let name = match self.places().into_iter().find(|p| p.0 == *address) {
            Some((_, told)) => told,
            None => known.name.clone(),
        };
        let radios = self.radios_of(address);
        let radios: Vec<String> = radios.iter().map(|r| told_radio(r).0).collect();
        let radio = self.device_at(address).and_then(|d| self.radio(d));
        let (color, state) = match radio {
            Some(radio) if let Some(problem) = radio.problem() => (hue().transmit_text, problem),
            Some(radio) if radio.is_connected() => (radio.color(), "Connected"),
            Some(_) => (hue().text_faint, "Connecting"),
            None if known.is_saved => (hue().text_faint, "Not connected"),
            None => (hue().mark, "New, needs its password"),
        };
        (name, radios.join(", "), color, state.to_string())
    }

    /// The facts of a station stand only on its first page; the public page always shows its own.
    pub fn shows_station_facts(&self) -> bool {
        self.shows_page() || self.manage.part == Part::Overview
    }

    fn station_tile(&self, i: usize, known: Known, cx: &mut Context<Self>) -> AnyElement {
        let (name, radios, color, state) = self.station_told(&known);
        let Known {
            address, is_saved, ..
        } = known;
        let shown = address.trim_start_matches("station://").to_string();
        let is_open = match is_saved {
            true => self.manage.open.as_ref() == Some(&address),
            false => self.manage.open.is_none() && self.text(ADDRESS) == address,
        };
        row()
            .id(("station tile", i))
            .w_full()
            .min_h(px(tap(56.0)))
            .px(px(12.0))
            .py(px(6.0))
            .gap(px(12.0))
            .rounded(px(10.0))
            .cursor_pointer()
            .border_2()
            .border_color(rgb(if is_open { hue().mark } else { hue().button }))
            .bg(rgb(hue().button))
            .child(square(color, 10.0).rounded(px(5.0)))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(two_lines(raw(&name), shown))
                    .children((!radios.is_empty()).then(|| dim(raw(radios)).text_size(px(small()))))
                    .child(dim(state).text_size(px(small()))),
            )
            .pressed(is_open)
            .on_click(Self::act(cx, move |s| match is_saved {
                true => s.open_station(&address),
                false => s.show_new_station(&address),
            }))
            .into_any_element()
    }

    /// All stations below each other, those that were found and those whose password is kept.
    pub fn station_tiles(&self, cx: &mut Context<Self>) -> Div {
        let known = self.known_stations().into_iter().enumerate();
        let tiles: Vec<_> = known.map(|(i, k)| self.station_tile(i, k, cx)).collect();
        let tile = |id: &'static str, picture, label: &'static str, about: &'static str| {
            row()
                .id(id)
                .w_full()
                .min_h(px(tap(46.0)))
                .px(px(12.0))
                .gap(px(12.0))
                .rounded(px(10.0))
                .cursor_pointer()
                .child(icon(picture, 19.0, hue().text_soft))
                .child(two_lines(label, about))
        };
        column()
            .w_full()
            .gap(px(6.0))
            .child(dim(self.distant.words()))
            .children(tiles)
            .child(
                tile(
                    "new station",
                    "plus",
                    "Add a station",
                    "Step by step, also for a Raspberry Pi",
                )
                .on_click(Self::act(cx, |s| s.show_new_station(""))),
            )
            .child(
                tile(
                    "ways to stations",
                    "map",
                    "From outside your home",
                    "Tailscale, NetBird and other ways",
                )
                .on_click(Self::act(cx, Self::show_remote)),
            )
    }

    /// Whether the public page of the open station has the screen now.
    fn shows_page(&self) -> bool {
        let page = self.told().map(|t| &t.0["station"]["page"]);
        self.manage.part == Part::Public
            && self.away_problem().is_none()
            && page.is_some_and(|p| p.is_object())
    }

    /// The open station as a screen of its own. `None` while the list and the guide for a new one are shown.
    pub fn open_screen(&self, cx: &mut Context<Self>) -> Option<Managed> {
        let open = self.manage.open.as_ref()?;
        let mut known = self.known_stations().into_iter();
        known.find(|k| k.is_saved && k.address == *open)?;
        Some(self.manage_screen(cx))
    }

    /// On a phone: whether the parts are listed, and not one of them shown.
    pub fn lists_parts(&self) -> bool {
        match self.shows_page() {
            true => !self.manage.page.inside,
            false => !self.manage.inside,
        }
    }

    /// One step back: from a part to their list on a phone, from the public page to its station, from a station to all.
    pub fn leave_station_part(&mut self) {
        self.editing = None;
        match (self.shows_page(), phone()) {
            (true, true) if self.manage.page.inside => self.manage.page.inside = false,
            (true, true) => self.manage.inside = false,
            (true, false) => self.manage.part = Part::Overview,
            (false, true) if self.manage.inside => self.manage.inside = false,
            (false, _) => {
                self.show_new_station("");
                self.tablet.station_new = false;
            }
        }
    }

    /// The guide for a new station, while none is open.
    pub fn station_cards(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![self.new_station_card(cx).into_any_element()]
    }

    /// The width of the list beside the chosen station.
    pub fn station_list_width(&self) -> f32 {
        (self.window.0 * 0.3).clamp(230.0, 340.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_station_without_a_name_is_called_like_its_computer() {
        assert_eq!(station_title("Shack", "station://10.0.0.2:7388"), "Shack");
        let unnamed = perfect_sdr_remote::UNNAMED;
        assert_eq!(
            station_title(unnamed, "station://shack.local:7388"),
            "shack"
        );
        assert_eq!(
            station_title("", "station://10.0.0.2:7388"),
            "Station 10.0.0.2"
        );
        assert_eq!(
            station_title("", "station://[fd00::1]:7388"),
            "Station [fd00::1]"
        );
    }
}
