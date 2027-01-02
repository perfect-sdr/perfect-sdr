// SPDX-License-Identifier: MPL-2.0

//! What a station shows first when it is opened: its radios as large cards with what they receive, then three small
//! cards for the people, the public page and the recordings. What is rarely needed is in the menus at the upper
//! right, and each of their lines opens a page with a way back.

use gpui::{AnyElement, Context, Div, SharedString, canvas, div, px, rgb};
use perfect_sdr_engine::with_radio;
use serde_json::Value;

use crate::manage::Part;
use crate::manage_kit::*;
use crate::public_view::PagePart;
use crate::station::*;
use crate::theme::*;
use crate::together::told_radio;
use crate::words::prelude::*;
use crate::words::{raw, t};

/// The menus at the upper right of a station.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Menu {
    /// The three dots: what is rarely needed of the station itself.
    More,
    /// The parts of the public page that are set once.
    PageSetUp,
}

impl Menu {
    pub fn title(self) -> &'static str {
        match self {
            Menu::More => "More",
            Menu::PageSetUp => "Set up the page",
        }
    }

    /// Where the menu stands on a large screen.
    pub fn key(self) -> &'static str {
        match self {
            Menu::More => "station more",
            Menu::PageSetUp => "page set up",
        }
    }
}

/// What a line of such a menu does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Run {
    Part(Part),
    Page(PagePart),
    Restart,
}

/// One line of a menu.
pub struct MenuLine {
    pub picture: &'static str,
    pub name: &'static str,
    /// What it is set to now, in a few words that are translated already. Empty where there is nothing to say.
    pub about: String,
    pub run: Run,
}

/// A card with one large value and a button.
fn small_card(name: &'static str, value: SharedString, about: SharedString) -> Div {
    column()
        .flex_1()
        .min_w(px(either(0.0, 220.0)))
        .p(px(either(12.0, 16.0)))
        .gap(px(4.0))
        .rounded(px(either(12.0, 10.0)))
        .bg(rgb(hue().panel))
        .child(dim(name).text_size(px(small())))
        .child(
            bold(value)
                .w_full()
                .truncate()
                .text_size(px(either(22.0, letters(24.0))))
                .text_color(rgb(hue().text_strong)),
        )
        .child(dim(about).w_full().text_size(px(small())))
}

impl Station {
    /// The lines of a menu of the open station.
    pub fn station_menu(&self, menu: Menu) -> Vec<MenuLine> {
        let told = self.told().map(|t| &t.0["station"]);
        match menu {
            Menu::More => {
                let mut lines = vec![MenuLine {
                    picture: "what",
                    name: "Details",
                    about: String::new(),
                    run: Run::Part(Part::Details),
                }];
                let restarts = told.is_some_and(|t| t["restarts"] == true);
                if restarts && self.away_problem().is_none() {
                    lines.push(MenuLine {
                        picture: "loop",
                        name: "Restart",
                        about: String::new(),
                        run: Run::Restart,
                    });
                }
                lines
            }
            Menu::PageSetUp => PagePart::SET_UP
                .into_iter()
                .map(|part| MenuLine {
                    picture: part.picture(),
                    name: part.title(),
                    about: match told {
                        Some(told) => self.part_words(part, &told["page"], &told["moving"]),
                        None => String::new(),
                    },
                    run: Run::Page(part),
                })
                .collect(),
        }
    }

    pub fn run_station_menu(&mut self, run: Run) {
        match run {
            Run::Part(part) => self.show_station_part(part),
            Run::Page(part) => self.show_page_part(part),
            Run::Restart => self.ask_away("The station starts again", "restart", Value::Null),
        }
    }

    /// A menu as lines, where there is no room for one that opens.
    pub fn menu_lines(&self, menu: Menu, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let lines = self.station_menu(menu).into_iter().map(|line| {
            let run = line.run;
            part_line(
                SharedString::from(format!("menu {}", line.name)),
                line.picture,
                line.name,
                raw(line.about),
                false,
            )
            .on_click(Self::act(cx, move |s| s.run_station_menu(run)))
            .into_any_element()
        });
        lines.collect()
    }

    /// The spectrum and waterfall of a radio that is in use here.
    fn live_picture(&self, radio: &Radio) -> Div {
        let look = self.look(radio, radio.center, radio.span, true);
        let scope = radio.scope.clone();
        div()
            .relative()
            .w_full()
            .h(px(either(120.0, wide(170.0))))
            .rounded(px(8.0))
            .overflow_hidden()
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, cx| {
                        scope.borrow_mut().paint(bounds, &look, window, cx)
                    },
                )
                .size_full(),
            )
    }

    /// Each radio of the station as a card: what it is and where, what it receives, and the way to it.
    pub fn radio_cards(&self, station: &str, cx: &mut Context<Self>) -> Vec<Div> {
        let mut cards = Vec::new();
        for (place, radio) in self.radios_of(station).iter().enumerate() {
            let device = self.device_of_radio(station, &radio.id);
            let used = device.and_then(|d| self.radio(d));
            let (name, whereabouts) = told_radio(radio);
            let color = used.map_or(hue().text_faint, Radio::color);
            let state = match used {
                Some(used) => match used.problem() {
                    Some(problem) => (t(problem).to_string(), hue().transmit_text),
                    None if used.is_connected() => (t("You are listening").to_string(), FINE),
                    None => (t("Connecting").to_string(), hue().text_dim),
                },
                None => (t("Free").to_string(), hue().text_dim),
            };
            let rx = device.and_then(|d| self.receivers.iter().find(|r| r.device == d));
            let tuned = rx.map(|rx| {
                format!(
                    "{} MHz {}",
                    crate::screen::mhz(rx.received()),
                    rx.mode.label()
                )
            });
            let picture = match used.filter(|r| r.is_connected() && r.problem().is_none()) {
                Some(used) => div().w_full().child(
                    self.live_picture(used)
                        .id(("station radio picture", place))
                        .picture(format!("{}, {}", t("Spectrum and waterfall"), name)),
                ),
                None => row()
                    .w_full()
                    .h(px(either(64.0, wide(170.0))))
                    .justify_center()
                    .gap(px(10.0))
                    .rounded(px(8.0))
                    .bg(rgb(hue().header))
                    .child(icon("spec", 26.0, hue().text_faint))
                    .child(dim("Listen to see what it receives")),
            };
            let address = with_radio(station, &radio.id);
            let label = format!(
                "{}, {name}",
                t(if device.is_some() { "Open" } else { "Listen" })
            );
            let go = match device {
                Some(device) => button(("open station radio", place), "Open", MAIN)
                    .named(label)
                    .on_click(Self::act(cx, move |s| {
                        s.show(Screen::Receive);
                        if let Some(at) = s.receivers.iter().position(|r| r.device == device) {
                            s.select(at);
                        }
                    })),
                None => button(("listen station radio", place), "Listen", MAIN)
                    .named(label)
                    .on_click(Self::act(cx, move |s| s.use_station(&address))),
            };
            let leave = device.map(|device| {
                button(("leave station radio", place), "Disconnect", Lit::No)
                    .named(format!("{}, {name}", t("Disconnect")))
                    .on_click(Self::act(cx, move |s| s.disconnect(device)))
            });
            cards.push(
                column()
                    .flex_1()
                    .min_w(px(either(0.0, 340.0)))
                    .p(px(either(12.0, 14.0)))
                    .gap(px(10.0))
                    .rounded(px(either(12.0, 10.0)))
                    .bg(rgb(hue().panel))
                    .child(picture)
                    .child(
                        row()
                            .w_full()
                            .gap(px(9.0))
                            .child(square(color, 12.0).rounded(px(3.0)))
                            .child(
                                bold(raw(name))
                                    .flex_shrink(1.0)
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(normal() + 3.0))
                                    .text_color(rgb(hue().text_strong)),
                            )
                            .child(dim(raw(whereabouts)).flex_none()),
                    )
                    .child(
                        row()
                            .w_full()
                            .gap(px(10.0))
                            .child(
                                column()
                                    .flex_1()
                                    .min_w_0()
                                    .children(tuned.map(|tuned| div().truncate().child(raw(tuned))))
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(small()))
                                            .text_color(rgb(state.1))
                                            .child(raw(state.0)),
                                    ),
                            )
                            .children(leave)
                            .child(go),
                    ),
            );
        }
        cards
    }

    /// People, public page and recordings, each with its state in one word and the button that leads there.
    pub fn station_small_cards(&self, told: &Value, cx: &mut Context<Self>) -> Div {
        let count = |of: &Value| of.as_array().map_or(0, Vec::len);
        let people = count(&told["users"]);
        let people = small_card(
            "People",
            raw((people + 1).to_string()),
            match people {
                0 => "Only you".into(),
                n => format!("{n} others may use it").into(),
            },
        )
        .child(
            row().pt(px(4.0)).child(
                button("invite people", "Invite", Lit::No)
                    .on_click(Self::act(cx, |s| s.show_station_part(Part::People))),
            ),
        );
        let page = &told["page"];
        let is_on = page["on"] == true;
        let listeners = count(&page["listeners"]);
        let public = small_card(
            "Public page",
            if is_on { "On".into() } else { "Off".into() },
            match (page.is_object(), is_on, listeners) {
                (false, ..) => "Set at the station itself".into(),
                (_, false, _) => "Listening in a browser, without this app".into(),
                (_, true, 0) => "Nobody listens now".into(),
                (_, true, n) => format!("{n} listen now").into(),
            },
        )
        .child(
            row().pt(px(4.0)).child(
                button(
                    "open public part",
                    if is_on { "Open" } else { "Turn on" },
                    Lit::No,
                )
                .named(if is_on {
                    "Open, Public page"
                } else {
                    "Turn on, Public page"
                })
                .on_click(Self::act(cx, |s| s.show_station_part(Part::Public))),
            ),
        );
        let recordings = small_card(
            "Recordings",
            "At the station".into(),
            "What it has recorded, and what it will".into(),
        )
        .child(
            row().pt(px(4.0)).child(
                button("show recordings there", "Show", Lit::No)
                    .named("Show, Recordings")
                    .on_click(Self::act(cx, |s| {
                        s.choose_station_place(s.manage.open.clone());
                        s.show_recordings();
                    })),
            ),
        );
        beside_each_other(vec![people, public, recordings])
    }
}
