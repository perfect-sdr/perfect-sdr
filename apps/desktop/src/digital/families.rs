// SPDX-License-Identifier: MPL-2.0

//! The choice of the mode: a column with all of them in groups, those that are used often at the top.

use gpui::{Context, Div, SharedString, div, px, rgb};

use super::kit::*;
use super::places::{Favorite, read, write};
use super::*;

/// The modes somebody uses often, and the frequencies that are kept with a mode.
pub const STARRED: &str = "Favorite modes";
pub const FAVORITES: &str = "Digital favorites";
pub const FIRST: &str = "PSK31; RTTY 45; CW";
/// Hides the column with the modes.
pub const PANE: &str = "Column with the modes";

/// The groups in the order of the list.
pub fn families() -> Vec<&'static str> {
    let mut all: Vec<&'static str> = Vec::new();
    for mode in modes() {
        let family = family_of(mode);
        if !all.contains(&family) {
            all.push(family);
        }
    }
    all
}

impl Station {
    /// Reads in this mode from now on, and sets the receiver to the kind of reception that belongs to it. The station
    /// that was read stays where it is.
    pub fn choose_digital(&mut self, mode: &'static str, reversed: bool) {
        self.at(At::On(Screen::Digital), |s| {
            let place = s.signal_place(s.digital.tabs.open, 0);
            s.set_option(MODE, mode);
            if s.is_on(REVERSED) != reversed {
                s.toggle(REVERSED);
            }
            let Some(rx) = s.receiver() else { return };
            let (now, device) = (rx.mode, rx.device);
            let wanted = match work(mode, false) {
                DigitalWork::Morse | DigitalWork::MorseBand => Mode::Cw,
                DigitalWork::Packets(PacketWay::Afsk1200 | PacketWay::Fsk9600) => Mode::Nfm,
                _ if now == Mode::Lsb => Mode::Lsb,
                _ => Mode::Usb,
            };
            if wanted == now {
                return;
            }
            s.set_mode(wanted);
            // Beside the dial in one kind of reception, on it in the other.
            let is_near = matches!(now, Mode::Usb | Mode::Lsb | Mode::Cw)
                && matches!(wanted, Mode::Usb | Mode::Lsb | Mode::Cw);
            if let Some(hz) = place.filter(|_| is_near && !s.is_on("Frequency lock"))
                && let Some(rx) = s.receiver()
            {
                let dial = hz - s.digital_offset(rx);
                s.tune_radio(device, dial);
            }
        });
    }

    /// The mode and the kind of reception go together, whichever of them was changed.
    pub fn follow_morse_mode(&mut self) {
        let rx = self.receivers.get(self.selected_on(Screen::Digital));
        let now = rx.map(|r| (r.id, r.mode));
        let before = std::mem::replace(&mut self.digital.was_in, now);
        if !self.digital.on_own_screen || now == before {
            return;
        }
        let is_cw = now.is_some_and(|n| n.1 == Mode::Cw);
        let reads_cw = self.option(MODE) == CW;
        if is_cw && !reads_cw {
            self.digital.text_mode = Some(self.option(MODE));
            self.set_option(MODE, CW);
        } else if !is_cw && reads_cw && before.is_some_and(|b| b.1 == Mode::Cw) {
            let mode = self.digital.text_mode.unwrap_or("PSK31");
            self.set_option(MODE, mode);
        }
    }

    /// The first tab goes to a usual frequency of the mode.
    pub fn go_to_usual(&mut self, hz: f64) {
        self.at(At::On(Screen::Digital), |s| {
            let mode = match work(s.option(MODE), false) {
                DigitalWork::Morse | DigitalWork::MorseBand => Mode::Cw,
                DigitalWork::Packets(PacketWay::Hf300) | DigitalWork::Text(_) => Mode::Usb,
                _ => Mode::Nfm,
            };
            s.jump_with(hz, mode);
        });
    }

    fn starred(&self) -> Vec<&'static str> {
        let text = self.text(STARRED);
        let known = |name: &str| modes().into_iter().find(|m| *m == name.trim());
        text.split(';').filter_map(known).collect()
    }

    pub fn star_mode(&mut self, mode: &'static str) {
        let mut all = self.starred();
        match all.iter().position(|m| *m == mode) {
            Some(place) => _ = all.remove(place),
            None => all.push(mode),
        }
        self.texts.insert(STARRED, all.join("; "));
        self.unsaved = true;
    }

    pub fn digital_favorites(&self) -> Vec<Favorite> {
        read(self.text(FAVORITES))
    }

    /// Where the receiver of the Digital screen is now, with its mode.
    fn favorite_here(&self) -> Option<Favorite> {
        let rx = self.receivers.get(self.selected_on(Screen::Digital))?;
        Some(Favorite {
            hz: self.on_air(rx).round(),
            mode: self.option(MODE).into(),
            reversed: self.is_on(REVERSED),
        })
    }

    /// Keeps the frequency and the mode, or forgets them if they were kept already.
    pub fn toggle_favorite(&mut self) {
        let Some(here) = self.favorite_here() else {
            return self.say("Connect a radio first");
        };
        let mut all = self.digital_favorites();
        match all.iter().position(|f| *f == here) {
            Some(place) => _ = all.remove(place),
            None => all.push(here),
        }
        self.texts.insert(FAVORITES, write(&all));
        self.unsaved = true;
    }

    pub fn open_favorite(&mut self, favorite: &Favorite) {
        let Some(mode) = modes().into_iter().find(|m| *m == favorite.mode) else {
            return;
        };
        self.show(Screen::Digital);
        self.choose_digital(mode, favorite.reversed);
        self.go_to_usual(favorite.hz);
    }

    /// The usual frequencies of the mode, and the ones that somebody keeps.
    pub fn digital_places(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let here = self.favorite_here();
        let family = family_of(self.option(MODE));
        let near = |hz: f64| here.as_ref().is_some_and(|h| (h.hz - hz).abs() < 50.0);
        let usual = places::usual(family, self.sky.home());
        let mut all: Vec<_> = usual
            .into_iter()
            .map(|(band, hz)| {
                small_chip(format!("usual {band}"), band, near(hz))
                    .on_click(Self::act(cx, move |s| s.go_to_usual(hz)))
            })
            .collect();
        let favorites = self.digital_favorites();
        let is_kept = here.as_ref().is_some_and(|h| favorites.contains(h));
        all.extend(favorites.into_iter().enumerate().map(|(i, favorite)| {
            let on = here.as_ref() == Some(&favorite);
            small_chip(
                format!("favorite {i}"),
                format!("★ {}", favorite.label()),
                on,
            )
            .on_click(Self::act(cx, move |s| s.open_favorite(&favorite)))
        }));
        let keep = if is_kept { "★ Kept" } else { "☆ Keep" };
        let keep = small_chip("keep place", keep, false);
        all.push(keep.on_click(Self::act(cx, Self::toggle_favorite)));
        all
    }

    fn mode_line(
        &self,
        list: &str,
        mode: &'static str,
        is_starred: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let on = self.option(MODE) == mode;
        let star = div()
            .id(SharedString::from(format!("star {list} {mode}")))
            .flex_none()
            .w(px(tap(24.0)))
            .text_center()
            .line_height(px(tap(26.0)))
            .cursor_pointer()
            .text_color(rgb(if is_starred {
                hue().accent
            } else {
                hue().text_dim
            }))
            .silent(if is_starred { "★" } else { "☆" })
            .named(format!("Favorite {mode}"))
            .pressed(is_starred)
            .on_click(Self::act(cx, move |s| s.star_mode(mode)));
        let line = entry(format!("{list} {mode}"), on)
            .flex_1()
            .min_w_0()
            .child(div().truncate().child(mode))
            .on_click(Self::act(cx, move |s| {
                s.choose_digital(mode, s.is_on(REVERSED));
            }));
        row().flex_none().child(line).child(star)
    }

    /// All modes: the favorites, and the groups that can be opened.
    pub fn digital_modes_list(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let starred = self.starred();
        let chosen = family_of(self.option(MODE));
        let mut lines = Vec::new();
        if !starred.is_empty() {
            lines.push(above("Favorites"));
            for mode in &starred {
                lines.push(self.mode_line("starred", mode, true, cx));
            }
            lines.push(above("All modes"));
        }
        for family in families() {
            let members: Vec<_> = modes()
                .into_iter()
                .filter(|m| family_of(m) == family)
                .collect();
            if let [only] = members[..] {
                lines.push(self.mode_line("mode", only, starred.contains(&only), cx));
                continue;
            }
            // The one with the mode is open until somebody closes it.
            let is_open = self.digital.folded.contains(family) != (family == chosen);
            let head = entry(format!("family {family}"), false)
                .flex_1()
                .child(bold(family).flex_1())
                .child(dim(members.len().to_string()).flex_none())
                .child(dim(if is_open { "▾" } else { "▸" }).flex_none())
                .on_click(Self::act(cx, move |s| {
                    if !s.digital.folded.remove(family) {
                        s.digital.folded.insert(family);
                    }
                }));
            lines.push(row().flex_none().child(head));
            if is_open {
                for mode in members {
                    let line = self.mode_line("mode", mode, starred.contains(&mode), cx);
                    lines.push(line.pl(px(tight(10.0))));
                }
            }
        }
        lines
    }

    /// What belongs to every mode, below the list.
    pub fn digital_mode_switches(&self, cx: &mut Context<Self>) -> Div {
        let speaks = self.is_speaking();
        let voice = small_chip(
            "voice",
            if speaks { "Stop speaking" } else { "Speak" },
            speaks,
        )
        .on_click(Self::act(cx, |s| {
            s.at(At::On(Screen::Digital), Self::toggle_speaking);
        }));
        let aprs = small_chip("aprs preset", "Receive APRS", false)
            .on_click(Self::act(cx, Self::receive_aprs));
        wrapped([
            self.switch_chip(REVERSED, "Other sideband", cx),
            aprs,
            voice,
        ])
        .children(self.info("Digital voice", cx))
    }

    /// The column with the modes, beside the waterfall.
    pub fn digital_modes_pane(&self, cx: &mut Context<Self>) -> Div {
        let list = column()
            .id("digital modes")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(self.digital_modes_list(cx));
        let head = row()
            .flex_none()
            .child(self.label("Mode", MODE, cx).flex_1())
            .children((!phone()).then(|| {
                small_chip("hide modes", "Hide", false).on_click(Self::act(cx, |s| s.toggle(PANE)))
            }));
        card()
            .min_h_0()
            .child(head)
            .child(self.scrolls("digital modes", list, cx))
            .child(self.digital_mode_switches(cx))
    }
}
