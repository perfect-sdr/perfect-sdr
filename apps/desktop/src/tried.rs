// SPDX-License-Identifier: MPL-2.0

//! What has been used with the real thing, and what is experimental because it has not.
//!
//! The list is `assets/tried.toml`; the website reads the same file. What is experimental has a tape at the top of its
//! screen or page of the settings, like at a building site, which leads to the whole list.

use std::sync::OnceLock;

use gpui::{Context, Div, PathBuilder, SharedString, Stateful, canvas, div, point, px, rgb};
use serde_json::{Value, json};
use toml::Table;

use crate::dialogs::Item;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

/// The page of the settings with the list.
pub const PAGE: &str = "Tested and experimental";
/// What the tape says.
pub const WORD: &str = "Experimental";
/// What the parts of a screen are called in the list, where they have no screen of their own.
pub const QO100: &str = "QO-100";
pub const MORSE: &str = "Morse";
pub const NOTE: &str = "Everything here passes the automatic tests. Tested means that it was also used with a real radio, service or \
                        device. If you use something experimental, tell us on GitHub how it went.";

const YELLOW: u32 = 0xe6b91e;
const BLACK: u32 = 0x1a1a1a;

struct Feature {
    name: String,
    about: String,
    proven: bool,
    /// Screens and pages of the settings.
    at: Vec<String>,
    /// Beginnings of the addresses of radios.
    radios: Vec<String>,
}

/// `None` if the file is wrong, which a test finds. `group` and `page` are only for the website.
fn read(text: &str) -> Option<Vec<Feature>> {
    let file: Table = text.parse().ok()?;
    let all = file.get("feature")?.as_array()?.iter();
    all.map(|f| {
        let words = |key: &str| Some(f.get(key)?.as_str()?.to_string());
        let list = |key: &str| {
            let all = f.get(key).and_then(|l| l.as_array()).into_iter().flatten();
            all.filter_map(|w| w.as_str().map(String::from)).collect()
        };
        Some(Feature {
            name: words("name")?,
            about: words("about")?,
            proven: f.get("proven")?.as_bool()?,
            at: list("at"),
            radios: list("radios"),
        })
    })
    .collect()
}

fn features() -> &'static [Feature] {
    static LIST: OnceLock<Vec<Feature>> = OnceLock::new();
    LIST.get_or_init(|| read(include_str!("../assets/tried.toml")).unwrap_or_default())
}

/// The first thing that is experimental on this screen or page of the settings.
fn experimental(place: &str) -> Option<&'static Feature> {
    features()
        .iter()
        .find(|f| !f.proven && f.at.iter().any(|a| a == place))
}

/// Whether radios with this address have not been tried.
pub fn is_untried_radio(address: &str) -> bool {
    let fits = |f: &&Feature| f.radios.iter().any(|r| address.starts_with(r.as_str()));
    features().iter().filter(fits).any(|f| !f.proven)
}

/// The lines of the page.
pub fn items() -> Vec<(&'static str, Item)> {
    let part = |title, proven| {
        let all = features().iter().filter(move |f| f.proven == proven);
        let lines = all.map(|f| (f.name.as_str(), Item::Fact(f.about.as_str())));
        std::iter::once((title, Item::Heading)).chain(lines)
    };
    part("Tested with the real thing", true)
        .chain(part(WORD, false))
        .collect()
}

pub fn state() -> Value {
    let all = features().iter();
    all.map(|f| {
        let state = if f.proven { "tested" } else { "experimental" };
        json!({"name": f.name, "state": state, "about": f.about})
    })
    .collect()
}

/// Black and yellow, slanted.
fn stripes(width: f32) -> Div {
    let paint = canvas(
        |_, _, _| {},
        |bounds, (), window, _| {
            let (high, step) = (bounds.size.height, px(9.0));
            let (left, top) = (bounds.origin.x, bounds.origin.y);
            let mut at = left;
            while at + high + step <= left + bounds.size.width {
                let mut path = PathBuilder::fill();
                path.move_to(point(at + high, top));
                path.line_to(point(at + high + step, top));
                path.line_to(point(at + step, top + high));
                path.line_to(point(at, top + high));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgb(BLACK));
                }
                at += step * 2.0;
            }
        },
    );
    div()
        .flex_none()
        .w(px(width))
        .h_full()
        .child(paint.size_full())
}

impl Station {
    /// The place in front of the person, as the list calls it.
    fn tried_place(&self) -> &'static str {
        let settings = match self.phone.on {
            true => self.dialog == Some(Dialog::Settings),
            false => self.tablet.is_in_settings(),
        };
        let page = match self.phone.on {
            true => self.is_on_phone_page(),
            false => self.tablet.is_on_page(),
        };
        match self.screen {
            _ if settings => self.page,
            _ if page => "",
            Screen::Satellites if self.shows_qo100() => QO100,
            screen => screen.label(),
        }
    }

    /// The tape across the top of what is in front of the person.
    pub fn caution(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let feature = experimental(self.tried_place())?;
        let small = phone();
        Some(
            div()
                .id("experimental")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.0))
                .h(px(Self::caution_height()))
                .w_full()
                .overflow_hidden()
                .whitespace_nowrap()
                .cursor_pointer()
                .bg(rgb(YELLOW))
                .text_color(rgb(BLACK))
                .text_size(px(if small { 13.0 } else { 12.5 }))
                .child(stripes(if small { 46.0 } else { 110.0 }))
                .child(div().flex_none().font_weight(BOLD).child(WORD))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(feature.about.as_str()),
                )
                .children((!small).then(|| stripes(110.0)))
                .on_click(Self::act(cx, |s| s.open_settings(PAGE))),
        )
    }

    /// How much of the screen the tape takes, 0 without one.
    pub fn caution_room(&self) -> f32 {
        match experimental(self.tried_place()) {
            Some(_) => Self::caution_height(),
            None => 0.0,
        }
    }

    fn caution_height() -> f32 {
        if desk() { 24.0 } else { 30.0 }
    }

    /// A piece of the tape for a part of a screen.
    pub fn caution_tag(
        &self,
        place: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        experimental(place)?;
        Some(
            div()
                .id(SharedString::from(format!("experimental {place}")))
                .flex()
                .flex_none()
                .items_center()
                .h(px(18.0))
                .px(px(6.0))
                .rounded(px(3.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .cursor_pointer()
                .bg(rgb(YELLOW))
                .text_color(rgb(BLACK))
                .text_size(px(11.0))
                .line_height(px(14.0))
                .font_weight(BOLD)
                .child(WORD)
                .on_click(Self::act(cx, |s| s.open_settings(PAGE))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogs::PAGES;

    #[test]
    fn reads_the_file() {
        assert!(features().len() > 30);
    }

    #[test]
    fn marks_only_places_that_exist() {
        let screens = Screen::ALL.map(Screen::label);
        for feature in features() {
            for place in &feature.at {
                let place = place.as_str();
                let there = screens.contains(&place)
                    || PAGES.contains(&place)
                    || [QO100, MORSE].contains(&place);
                assert!(there, "{place}");
            }
            assert!(feature.about.ends_with('.'), "{}", feature.name);
        }
    }

    #[test]
    fn knows_which_radios_were_used() {
        for address in ["usb", "usb:hackrf/1", "kiwi://a:8073", "station://a:7388"] {
            assert!(is_untried_radio(address), "{address}");
        }
        for address in ["", "192.168.1.5:1234", "sdr://a:5555"] {
            assert!(!is_untried_radio(address), "{address}");
        }
    }
}
