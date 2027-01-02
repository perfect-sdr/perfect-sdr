// SPDX-License-Identifier: MPL-2.0

//! How the public page of a station is shown to its owner. It has a screen of its own: on top whether it is on, its address
//! and the numbers of now, at the left its parts with what each is set to, and beside them the chosen part with everything in
//! it laid out. Nothing opens or closes. What the fields mean is in `public_page.rs`, the bands are in `public_bands.rs`.

use gpui::{AnyElement, Context, Div, SharedString, Stateful, div, px, rgb};
use serde_json::{Value, json};

use crate::manage::Part;
use crate::manage_kit::*;
use crate::phone::kit::two_lines;
use crate::public_page::*;
use crate::station::*;
use crate::station_inside::Menu;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::{raw, t};

/// The parts of the page, from the top to the bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PagePart {
    #[default]
    Now,
    Bands,
    Rules,
    Look,
    Address,
    Events,
    Sites,
    MoveIn,
}

impl PagePart {
    pub const ALL: [PagePart; 8] = [
        PagePart::Now,
        PagePart::Bands,
        PagePart::Rules,
        PagePart::Look,
        PagePart::Address,
        PagePart::Events,
        PagePart::Sites,
        PagePart::MoveIn,
    ];

    /// What is set once, and stands in the menu at the upper right.
    pub const SET_UP: [PagePart; 6] = [
        PagePart::Rules,
        PagePart::Look,
        PagePart::Address,
        PagePart::Events,
        PagePart::Sites,
        PagePart::MoveIn,
    ];

    pub fn title(self) -> &'static str {
        match self {
            PagePart::Now => "Listeners and messages",
            PagePart::Bands => "Bands",
            PagePart::Rules => "Permissions and limits",
            PagePart::Look => "What the page shows",
            PagePart::Address => "Address on the internet",
            PagePart::Events => EVENTS,
            PagePart::Sites => "Other websites and stations",
            PagePart::MoveIn => MOVE_IN,
        }
    }

    pub fn picture(self) -> &'static str {
        match self {
            PagePart::Now => "stats",
            PagePart::Bands => "spec",
            PagePart::Rules => "lock",
            PagePart::Look => "sstv",
            PagePart::Address => "nav",
            PagePart::Events => "cal",
            PagePart::Sites => "out",
            PagePart::MoveIn => "folder",
        }
    }

    /// What of the settings belongs to it, as the station calls it.
    pub fn keys(self) -> &'static [&'static str] {
        match self {
            PagePart::Now | PagePart::MoveIn => &[],
            PagePart::Bands => &["band", "choose"],
            PagePart::Rules => &[
                "open",
                "listeners",
                "each",
                "minutes",
                "idle",
                "decode",
                "rewind",
                "statistics",
                "messages",
            ],
            PagePart::Look => &[
                "title", "callsign", "locator", "antenna", "radio", "computer", "text", "link",
                "donate", "color", "logo",
            ],
            PagePart::Address => &["domain"],
            PagePart::Events => &["event", "members"],
            PagePart::Sites => &["sites", "station"],
        }
    }
}

/// What a screen of this kind is made of. The layouts of a computer and of a phone put it together.
pub struct Managed {
    /// Where the button at the top left leads back to.
    pub back: SharedString,
    pub title: SharedString,
    /// One word beside the title with its color, such as whether the station is reached.
    pub state: Option<(SharedString, u32)>,
    /// The buttons at the top right.
    pub deeds: Vec<AnyElement>,
    /// The menus at the top right, behind the buttons.
    pub menus: Vec<Menu>,
    /// What the owner should look at, below the facts.
    pub problems: Vec<Div>,
    pub parts: Vec<Stateful<Div>>,
    /// The chosen part.
    pub cards: Vec<AnyElement>,
    /// `None` where nothing is saved, or the station cannot be asked.
    pub bar: Option<Div>,
}

/// What the owner should look at, in words that are translated.
fn problems(told: &Value) -> Vec<String> {
    let mut all = Vec::new();
    let domain = &told["domain"];
    for problem in [&domain["problem"], &domain["certificate"]["problem"]] {
        all.extend(problem.as_str().map(|p| t(p).to_string()));
    }
    for band in told["settings"]["band"].as_array().into_iter().flatten() {
        let number = |key: &str| band[key].as_f64();
        if let (Some(center), Some(start)) = (number("center"), number("frequency")) {
            let width = number("width").unwrap_or(960.0);
            if (center - start).abs() > width / 2.0 {
                let why = "Visitors begin outside of the band and hear nothing. Open Bands, and save it again";
                all.push(t(why).to_string());
            }
        }
    }
    let open = told["settings"]["open"].as_array();
    if open.is_some_and(Vec::is_empty) {
        all.push(t("Visitors may hear nothing. Choose what is open to them").to_string());
    }
    let here = told["listeners"].as_array().map_or(0, Vec::len) as u64;
    if told["places"].as_u64().is_some_and(|p| p > 0 && here >= p) {
        all.push(t("All places are taken. The next visitor has to wait").to_string());
    }
    all
}

fn joined(parts: impl IntoIterator<Item = String>) -> String {
    let parts = parts.into_iter().filter(|p| !p.is_empty());
    parts.collect::<Vec<_>>().join(" · ")
}

/// `#4f9de0` as a number. The yellow of the page without one.
fn page_color(text: &str) -> u32 {
    let digits = text.trim().strip_prefix('#').filter(|d| d.len() == 6);
    let color = digits.and_then(|d| u32::from_str_radix(d, 16).ok());
    color.unwrap_or(0xe6c63c)
}

impl Station {
    /// Opens one part of the public page.
    pub fn show_page_part(&mut self, part: PagePart) {
        self.show_station_part(Part::Public);
        self.editing = None;
        self.manage.page.part = part;
    }

    /// Switches the page on or off at once. The station starts again for it.
    fn switch_page(&mut self) {
        self.manage.page.on = !self.manage.page.on;
        if self.manage.page.on && self.manage.page.bands.is_empty() {
            self.manage.page.on = false;
            self.show_new_bands();
            return self.say("Choose first what visitors hear");
        }
        self.save_page();
    }

    /// Where the page is: for everybody, and in the own network.
    pub fn page_places(&self, told: &Value) -> (Option<String>, Option<String>) {
        if told["on"] != true {
            return (None, None);
        }
        let far = told["domain"]["link"].as_str().map(String::from);
        (far, self.page_link(told))
    }

    /// One part of the public page as a page of its own, with the way back to the page. `None` while its front is
    /// shown, which is a tab of the station, and for a station that cannot have a page.
    pub fn page_screen(
        &self,
        told: &Value,
        moving: &Value,
        cx: &mut Context<Self>,
    ) -> Option<Managed> {
        let chosen = self.manage.page.part;
        if !told.is_object() || !told["settings"].is_object() || chosen == PagePart::Now {
            return None;
        }
        Some(Managed {
            back: PAGE.into(),
            title: chosen.title().into(),
            state: None,
            deeds: Vec::new(),
            menus: Vec::new(),
            problems: Vec::new(),
            parts: Vec::new(),
            cards: self.page_cards(chosen, told, moving, cx),
            bar: self.page_bar(cx),
        })
    }

    fn page_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let changed: Vec<String> = self
            .page_changes()
            .into_iter()
            .map(|c| t(c).to_string())
            .collect();
        Some(save_bar(
            raw(changed.join(", ")),
            button("discard public page", "Discard", Lit::No)
                .named("Discard what is not saved")
                .on_click(Self::act(cx, Self::discard_page)),
            button("save public page", "Save and restart", MAIN)
                .named("Save the public page and restart")
                .on_click(Self::act(cx, Self::save_page)),
        ))
    }

    /// The front of the public page, a tab of its station: the switch with the address, three numbers, the bands as
    /// cards, then who listens and what was written. `None` for a station that cannot have a page.
    pub fn page_front(
        &self,
        told: &Value,
        cx: &mut Context<Self>,
    ) -> Option<(Vec<AnyElement>, Option<Div>)> {
        if !told.is_object() {
            return None;
        }
        let is_on = told["on"] == true;
        let has_settings = told["settings"].is_object();
        let (far, near) = self.page_places(told);
        let link = far.clone().or(near.clone());
        let words = if is_on {
            "The page is on"
        } else {
            "The page is off"
        };
        let label = if is_on { "Switch off" } else { "Switch on" };
        let address: SharedString = match (&link, is_on) {
            (Some(link), _) => raw(link),
            (None, true) => "Nobody reaches it".into(),
            (None, false) => {
                "Everybody can listen in a browser, without a password and without this app".into()
            }
        };
        let mut top = row()
            .flex_none()
            .w_full()
            .flex_wrap()
            .p(px(either(12.0, 16.0)))
            .gap(px(12.0))
            .rounded(px(either(12.0, 10.0)))
            .bg(rgb(hue().panel))
            .children(has_settings.then(|| {
                switch("public page", format!("{label}, {PAGE}"), is_on)
                    .on_click(Self::act(cx, Self::switch_page))
            }))
            .child(
                column()
                    .flex_1()
                    .min_w(px(either(150.0, 240.0)))
                    .child(
                        bold(words)
                            .text_size(px(normal() + 3.0))
                            .text_color(rgb(hue().text_strong)),
                    )
                    .child(dim(address).w_full()),
            );
        if let Some(link) = link {
            let (opened, copied) = (link.clone(), link);
            top = top
                .child(
                    button("open public page", "Show the page", MAIN)
                        .flex_none()
                        .on_click(Self::act(cx, move |s| s.shared.open = Some(opened.clone()))),
                )
                .child(
                    button("copy public page", "Copy address", Lit::No)
                        .flex_none()
                        .on_click(Self::act(cx, move |s| {
                            s.copy = Some(copied.clone());
                            s.say("The address is copied");
                        })),
                );
        }
        let mut cards = vec![top.into_any_element()];
        let wrong = if is_on { problems(told) } else { Vec::new() };
        cards.extend(wrong.into_iter().map(|problem| {
            row()
                .flex_none()
                .w_full()
                .items_start()
                .gap(px(10.0))
                .text_color(rgb(hue().transmit_text))
                .child(
                    square(hue().transmit_text, 8.0)
                        .rounded(px(4.0))
                        .mt(px(6.0)),
                )
                .child(div().flex_1().min_w_0().child(raw(problem)))
                .into_any_element()
        }));
        let count = |name: &str| told[name].as_array().map_or(0, Vec::len);
        if is_on {
            let today = &told["days"][0];
            let number = |key: &str| today[key].as_f64().unwrap_or(0.0);
            let listeners = match told["places"].as_u64() {
                Some(places) => format!("{} / {places}", count("listeners")),
                None => count("listeners").to_string(),
            };
            let numbers = [
                ("Listening now", listeners, String::new()),
                (
                    "Today",
                    number("visits").to_string(),
                    format!("{}, {}", t("visits"), hours(number("heard"))),
                ),
                ("Messages", count("letters").to_string(), String::new()),
            ];
            let numbers = numbers.map(|(name, value, about)| {
                column()
                    .flex_1()
                    .min_w(px(either(0.0, 170.0)))
                    .px(px(either(12.0, 16.0)))
                    .py(px(12.0))
                    .gap(px(2.0))
                    .rounded(px(either(12.0, 10.0)))
                    .bg(rgb(hue().panel))
                    .child(dim(name).text_size(px(small())))
                    .child(
                        bold(raw(value))
                            .text_size(px(either(22.0, letters(26.0))))
                            .text_color(rgb(hue().text_strong)),
                    )
                    .children((!about.is_empty()).then(|| dim(raw(about)).text_size(px(small()))))
            });
            cards.push(
                row()
                    .flex_none()
                    .w_full()
                    .items_stretch()
                    .gap(px(10.0))
                    .children(numbers)
                    .into_any_element(),
            );
        }
        if has_settings {
            cards.push(
                bold("Bands")
                    .flex_none()
                    .pt(px(6.0))
                    .text_size(px(normal() + 3.0))
                    .text_color(rgb(hue().text_strong))
                    .into_any_element(),
            );
            cards.push(self.band_cards(told, cx).into_any_element());
        }
        if is_on {
            cards.extend(self.now_part(told, cx));
        }
        if phone() && has_settings {
            cards.push(
                bold(Menu::PageSetUp.title())
                    .flex_none()
                    .pt(px(6.0))
                    .text_size(px(normal() + 3.0))
                    .into_any_element(),
            );
            cards.extend(self.menu_lines(Menu::PageSetUp, cx));
        }
        let unsaved = !self.page_changes().is_empty();
        let bar = (has_settings && unsaved)
            .then(|| self.page_bar(cx))
            .flatten();
        Some((cards, bar))
    }

    /// What a part is set to, in the list at the left. Already translated.
    pub fn part_words(&self, part: PagePart, told: &Value, moving: &Value) -> String {
        let settings = &told["settings"];
        let word = |name: &'static str| self.text(name).trim().to_string();
        let count = |name: &str| told[name].as_array().map_or(0, Vec::len);
        let page = &self.manage.page;
        match part {
            PagePart::Now => joined([
                match count("listeners") {
                    _ if told["on"] != true => t("The page is off").to_string(),
                    0 => t("Nobody listens now").to_string(),
                    n => t(&format!("{n} listen now")).to_string(),
                },
                match count("letters") {
                    0 => String::new(),
                    n => t(&format!("{n} messages")).to_string(),
                },
                match count("blocked") {
                    0 => String::new(),
                    n => t(&format!("{n} blocked")).to_string(),
                },
            ]),
            PagePart::Bands => match self.bands_words() {
                empty if empty.is_empty() => {
                    t("Choose a band, that is enough to begin").to_string()
                }
                words => words,
            },
            PagePart::Rules => {
                let places = match word(PLACES) {
                    empty if empty.is_empty() => "10".to_string(),
                    places => places,
                };
                let open = OPENS
                    .iter()
                    .filter(|o| page.open.iter().any(|w| w.starts_with(o.0)));
                let open = open.map(|o| t(o.1).to_string());
                joined(std::iter::once(t(&format!("{places} places")).to_string()).chain(open))
            }
            PagePart::Look => match joined([CALLSIGN, LOCATOR, ANTENNA].map(word)) {
                empty if empty.is_empty() => {
                    t("Say who you are and what antenna you have").to_string()
                }
                words => words,
            },
            PagePart::Address => match settings["domain"]["name"].as_str() {
                Some(name) if !name.is_empty() => name.to_string(),
                _ => t("None, only your own network reaches the page").to_string(),
            },
            PagePart::Events => {
                let events = page.events.iter().flatten();
                let names = events.filter_map(|e| e["name"].as_str().map(String::from));
                match joined(names) {
                    empty if empty.is_empty() => t("Nothing is announced").to_string(),
                    words => words,
                }
            }
            PagePart::Sites => {
                let sites = self
                    .text(SITES)
                    .split([',', ';'])
                    .filter(|s| !s.trim().is_empty());
                let friends = self
                    .text(FRIENDS)
                    .split([' ', ',', ';'])
                    .filter(|s| !s.is_empty());
                match (sites.count(), friends.count()) {
                    (0, 0) => t("Only your own page shows the receiver").to_string(),
                    (sites, friends) => joined([
                        t(&format!("{sites} websites")).to_string(),
                        t(&format!("{friends} stations")).to_string(),
                    ]),
                }
            }
            PagePart::MoveIn => match moving["program"].as_str() {
                Some(program) => t(&format!("{program} was found")).to_string(),
                None => t("Takes over its bands, names and logo").to_string(),
            },
        }
    }

    fn page_cards(
        &self,
        part: PagePart,
        told: &Value,
        moving: &Value,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        match part {
            PagePart::Now => self.now_part(told, cx),
            PagePart::Bands => self.bands_part(told, cx),
            PagePart::Rules => self.rules_part(cx),
            PagePart::Look => self.look_part(told, cx),
            PagePart::Address => self.address_part(told, cx),
            PagePart::Events => self.events_part(told, cx),
            PagePart::Sites => self.sites_part(told, cx),
            PagePart::MoveIn => vec![self.move_in_card(moving, cx).into_any_element()],
        }
    }

    /// A line with a field at its right.
    fn field_line(
        &self,
        label: &'static str,
        name: &'static str,
        about: &'static str,
        hint: &'static str,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        set_line(
            self.label(label, name, cx),
            about,
            boxed(width, self.field(name, hint, cx)),
        )
    }

    // Listeners and messages

    fn listener(i: usize, told: &Value, cx: &mut Context<Self>) -> Div {
        let address = told["address"].as_str().unwrap_or_default();
        let since = crate::cluster::age(now() - told["since"].as_f64().unwrap_or(0.0));
        let does = match (told["frequency"].as_f64(), told["mode"].as_str()) {
            (Some(hz), Some(mode)) if told["sound"] == true => {
                format!("{:.1} kHz {mode}", hz / 1e3)
            }
            _ => "Only looks".to_string(),
        };
        let id = told["id"].clone();
        let from = [
            told["band"].as_str(),
            told["site"].as_str(),
            told["event"].as_str(),
        ];
        let from = from.into_iter().flatten().map(String::from);
        let from = joined(from.chain([since]));
        set_line(
            bold(raw(address)),
            "",
            row()
                .flex_shrink(1.0)
                .min_w_0()
                .gap(px(12.0))
                .child(
                    column()
                        .flex_shrink(1.0)
                        .min_w_0()
                        .items_end()
                        .child(div().truncate().child(does))
                        .child(dim(raw(from)).truncate().text_size(px(small()))),
                )
                .child(
                    button(("block listener", i), "Block for a day", false)
                        .flex_none()
                        .named(format!("Block for a day, {}", raw(address)))
                        .on_click(Self::act(cx, move |s| {
                            let with = json!({"whom": id, "hours": 24});
                            s.ask_away("Nobody gets in from there now", "block", with);
                        })),
                ),
        )
    }

    fn blocked(i: usize, told: &Value, cx: &mut Context<Self>) -> Div {
        let address = told["address"].as_str().unwrap_or_default().to_string();
        let until = told["until"].as_f64();
        let words = until.map_or("Blocked for good".to_string(), |until| {
            format!(
                "Blocked until {} {} UTC",
                date_at(until),
                &clock_at(until)[..5]
            )
        });
        let shown = raw(&address);
        let (always, allowed) = (address.clone(), address);
        row()
            .w_full()
            .gap(px(8.0))
            .border_t_1()
            .border_color(rgb(hue().line))
            .child(two_lines(shown.clone(), words))
            .children(until.map(|_| {
                button(("block always", i), "For good", false)
                    .flex_none()
                    .named(format!("Block for good, {shown}"))
                    .on_click(Self::act(cx, move |s| {
                        let with = json!({"whom": always});
                        s.ask_away("Nobody gets in from there now", "block", with);
                    }))
            }))
            .child(
                button(("allow again", i), "Let in again", false)
                    .flex_none()
                    .named(format!("Let in again, {shown}"))
                    .on_click(Self::act(cx, move |s| {
                        let with = json!({"address": allowed});
                        s.ask_away("The station lets this address in again", "allow", with);
                    })),
            )
    }

    /// What visitors wrote. It is from strangers, so nothing in it can be pressed.
    fn letter(i: usize, told: &Value, cx: &mut Context<Self>) -> Div {
        let word = |key: &str| told[key].as_str().unwrap_or_default().to_string();
        let time = told["time"].as_f64().unwrap_or(0.0);
        let (name, contact) = (word("name"), word("contact"));
        let when = format!("{} {} UTC", date_at(time), &clock_at(time)[..5]);
        let from = [name.clone(), contact, when];
        let from: Vec<String> = from.into_iter().filter(|p| !p.is_empty()).collect();
        let id = told["id"].clone();
        row()
            .w_full()
            .items_start()
            .py(px(6.0))
            .gap(px(8.0))
            .border_t_1()
            .border_color(rgb(hue().line))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.0))
                    .child(dim(raw(from.join(" · "))))
                    .child(div().w_full().child(raw(word("text")))),
            )
            .child(
                button(("delete letter", i), "Delete", false)
                    .flex_none()
                    .named(format!("Delete the message of {}", raw(name)))
                    .on_click(Self::act(cx, move |s| {
                        s.ask_away("The message is deleted", "remove_letter", json!({"id": id}));
                    })),
            )
    }

    /// A line that all visitors see at once, without a restart.
    fn notice_card(&self, told: &Value, cx: &mut Context<Self>) -> Div {
        let is_shown = told["notice"].as_str().is_some_and(|n| !n.is_empty());
        sheet(self.label(NOTICE, NOTICE, cx)).child(
            row()
                .w_full()
                .flex_wrap()
                .gap(px(8.0))
                .child(div().flex_1().min_w(px(180.0)).child(self.field(
                    NOTICE,
                    "Such as Antenna work until 18:00",
                    cx,
                )))
                .child(
                    button("show notice", "Show it now", MAIN)
                        .flex_none()
                        .on_click(Self::act(cx, Self::show_notice)),
                )
                .children(is_shown.then(|| {
                    button("remove notice", "Take it away", Lit::No)
                        .flex_none()
                        .on_click(Self::act(cx, |s| {
                            s.texts.insert(NOTICE, String::new());
                            s.show_notice();
                        }))
                })),
        )
    }

    /// What was heard in the last 30 days and at which hours. The station never says by whom.
    fn statistics_lines(told: &Value) -> Vec<Div> {
        let hours_heard: Vec<f64> = (told["hours"].as_array().into_iter().flatten())
            .filter_map(Value::as_f64)
            .collect();
        let most = hours_heard.iter().copied().fold(0.0, f64::max);
        if hours_heard.len() != 24 || most <= 0.0 {
            return Vec::new();
        }
        let busiest = hours_heard.iter().position(|h| *h == most).unwrap_or(0);
        let bars = hours_heard.iter().map(|heard| {
            div()
                .flex_1()
                .h(px((heard / most * 64.0).max(1.0) as f32))
                .rounded_t(px(2.0))
                .bg(rgb(hue().text_dim))
        });
        let list = |kind: &str, name: &dyn Fn(&Value) -> String| -> String {
            let all = told[kind].as_array().into_iter().flatten().take(8);
            let all = all.map(|one| {
                let seconds = one["heard"].as_f64().unwrap_or(0.0);
                format!("{} ({})", name(one), hours(seconds))
            });
            all.collect::<Vec<_>>().join(", ")
        };
        let word = |one: &Value| one["name"].as_str().unwrap_or_default().to_string();
        let spot = |one: &Value| {
            let mode = one["mode"].as_str().unwrap_or_default();
            let khz = one["frequency"].as_f64().unwrap_or(0.0) / 1e3;
            format!("{khz} {mode}")
        };
        let lines = [
            ("Heard most", list("spots", &spot)),
            ("Bands", list("bands", &word)),
            ("Countries", list("countries", &word)),
            ("Websites", list("sites", &word)),
        ];
        let lines = lines.into_iter().filter(|l| !l.1.is_empty());
        let lines = lines.map(|(name, text)| {
            set_line(
                dim(name),
                "",
                div().flex_1().min_w_0().text_right().child(raw(text)),
            )
        });
        let scale = row()
            .w_full()
            .justify_between()
            .text_size(px(small()))
            .children(["0", "6", "12", "18", "23"].map(|h| dim(raw(h))));
        let chart = column()
            .w_full()
            .gap(px(3.0))
            .child(note(format!(
                "Most is heard at {busiest}:00 UTC. The hours of the day, last 30 days"
            )))
            .child(
                row()
                    .w_full()
                    .h(px(64.0))
                    .items_end()
                    .gap(px(3.0))
                    .children(bars),
            )
            .child(scale);
        std::iter::once(chart).chain(lines).collect()
    }

    fn now_part(&self, told: &Value, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if told["on"] != true {
            let off = sheet("The page is off").child(note(
                "When it is on, everybody can listen in a browser, without a password and without this app",
            ));
            return vec![off.into_any_element()];
        }
        let list = |name: &str| told[name].as_array().cloned().unwrap_or_default();
        let here = list("listeners");
        let count = match told["places"].as_u64() {
            Some(places) => format!("{} / {places}", here.len()),
            None => here.len().to_string(),
        };
        let listeners = sheet(sheet_head(
            "Listeners",
            vec![dim(raw(count)).into_any_element()],
        ))
        .children(
            here.iter()
                .enumerate()
                .map(|(i, l)| Self::listener(i, l, cx)),
        )
        .children(here.is_empty().then(|| note("Nobody listens now")));
        let letters = list("letters");
        let blocked = list("blocked");
        let mail = sheet("Messages from visitors")
            .children(
                letters
                    .iter()
                    .enumerate()
                    .map(|(i, l)| Self::letter(i, l, cx)),
            )
            .children(letters.is_empty().then(|| {
                note(match self.manage.page.offers[2] {
                    true => "Nobody has written yet",
                    false => "Visitors cannot write to you. Permissions and limits has the switch",
                })
            }))
            .children((!blocked.is_empty()).then(|| bold("Blocked").pt(px(8.0))))
            .children(
                blocked
                    .iter()
                    .enumerate()
                    .map(|(i, b)| Self::blocked(i, b, cx)),
            );
        let days = list("days");
        let sums = |name: &'static str, days: &[Value]| {
            let sum = |key: &str| -> f64 { days.iter().filter_map(|d| d[key].as_f64()).sum() };
            let most = days.iter().filter_map(|d| d["most"].as_u64()).max();
            set_line(
                dim(name),
                "",
                div().flex_1().min_w_0().text_right().child(format!(
                    "{} visits, {} heard, at most {} at once, {} sent",
                    sum("visits"),
                    hours(sum("heard")),
                    most.unwrap_or(0),
                    size(sum("bytes")),
                )),
            )
        };
        let usage = sheet("How much it is used")
            .children(days.first().map(|d| sums("Today", std::slice::from_ref(d))))
            .children((days.len() > 1).then(|| sums("Last 30 days", &days[..days.len().min(30)])))
            .children(Self::statistics_lines(&told["statistics"]));
        vec![
            listeners.flex_none().into_any_element(),
            self.notice_card(told, cx).flex_none().into_any_element(),
            beside_each_other(vec![mail, usage]).into_any_element(),
        ]
    }

    // Permissions and limits

    fn rules_part(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let page = &self.manage.page;
        let is_open = |word: &str| page.open.iter().any(|w| w.starts_with(word));
        let opens = OPENS.iter().enumerate().map(|(i, (word, label, about))| {
            let on = is_open(word);
            set_line(
                *label,
                about,
                switch(("public open", i), *label, on).on_click(Self::act(cx, move |s| {
                    let open = &mut s.manage.page.open;
                    match on {
                        true => open.retain(|w| !w.starts_with(word)),
                        false => open.push((*word).into()),
                    }
                })),
            )
        });
        let opens: Vec<_> = opens.collect();
        let hear = sheet(self.label(OPEN, OPEN, cx))
            .children(opens)
            .child(self.field_line(
                "Ranges of your own, in kHz",
                RANGES,
                "",
                "Such as 7000-7200, 156000-157000",
                230.0,
                cx,
            ))
            .child(note(
                "Only this part of a band is heard. In many countries it is forbidden to pass on what is not meant for everybody. You answer for what you open",
            ))
            .child(bold("How many, and for how long").pt(px(8.0)))
            .child(self.field_line(PLACES, PLACES, "Ten listeners need about 1 Mbit/s of upload", "10", 110.0, cx))
            .child(self.field_line(EACH, EACH, "", "3", 110.0, cx))
            .child(self.field_line(MINUTES, MINUTES, "", "No limit", 110.0, cx))
            .child(self.field_line(
                IDLE,
                IDLE,
                "Only while all places are taken",
                "60",
                110.0,
                cx,
            ));
        let reads = READS.iter().zip(page.reads).enumerate();
        let reads = reads.map(|(i, ((_, label), on))| {
            set_line(
                *label,
                "",
                switch(("page reads", i), *label, on)
                    .on_click(Self::act(cx, move |s| s.manage.page.reads[i] = !on)),
            )
        });
        let reads: Vec<_> = reads.collect();
        let offers = OFFERED.iter().zip(page.offers).enumerate();
        let offers = offers.map(|(i, ((label, key, about), on))| {
            let seconds =
                (*key == "rewind" && on).then(|| boxed(90.0, self.field(REWIND, "30", cx)));
            set_line(
                *label,
                about,
                row()
                    .flex_none()
                    .gap(px(10.0))
                    .children(seconds)
                    .children((*key == "rewind" && on).then(|| dim("s")))
                    .child(
                        switch(("page offers", i), *label, on)
                            .on_click(Self::act(cx, move |s| s.manage.page.offers[i] = !on)),
                    ),
            )
        });
        let offers: Vec<_> = offers.collect();
        let offer = sheet(self.label(OFFERS, OFFERS, cx))
            .children(reads)
            .children(offers)
            .child(note(
                "The station reads once for all visitors, and only while somebody is there",
            ));
        vec![beside_each_other(vec![hear, offer]).into_any_element()]
    }

    // What the page shows

    /// A small picture of the page, made of what the fields say.
    fn page_preview(&self, told: &Value) -> Div {
        let word = |name: &'static str| self.text(name).trim().to_string();
        let color = page_color(self.text(COLOR));
        let title = match word(TITLE) {
            empty if empty.is_empty() => self.open_station_name(),
            title => title,
        };
        let places = word(PLACES);
        let places = if places.is_empty() {
            "10".into()
        } else {
            places
        };
        let here = told["listeners"].as_array().map_or(0, Vec::len);
        let under = joined([word(CALLSIGN), word(LOCATOR), format!("{here} / {places}")]);
        let bands = self.manage.page.bands.iter().enumerate().map(|(i, band)| {
            let name = band["name"].as_str().unwrap_or("?").to_string();
            div()
                .flex_none()
                .px(px(10.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .map(|d| match i {
                    0 => d
                        .bg(rgb(color))
                        .text_color(rgb(0x111111))
                        .font_weight(gpui::FontWeight::BOLD),
                    _ => d.bg(rgb(0x2a2a2a)).text_color(rgb(0xdddddd)),
                })
                .child(raw(name))
        });
        let first = self.manage.page.bands.first();
        let spot = first.and_then(|band| {
            let khz = band["frequency"].as_f64().or(band["center"].as_f64())?;
            let mode = band["mode"].as_str().unwrap_or_default();
            Some((format!("{khz:.2}"), format!("kHz {mode}")))
        });
        // A few signals, always the same ones.
        let signals = [0.12_f32, 0.31, 0.52, 0.68, 0.87].map(|at| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(gpui::relative(at))
                .w(px(5.0))
                .bg(gpui::linear_gradient(
                    180.0,
                    gpui::linear_color_stop(rgb(0xffb43c), 0.0),
                    gpui::linear_color_stop(rgb(0xc8641e), 1.0),
                ))
        });
        let facts = [
            ("Antenna", word(ANTENNA)),
            ("Radio", word(RADIO)),
            ("Computer", word(COMPUTER)),
        ];
        let facts = facts.into_iter().filter(|f| !f.1.is_empty());
        let facts = facts.map(|(name, value)| {
            row()
                .gap(px(6.0))
                .text_size(px(small()))
                .text_color(rgb(0xa3a3a3))
                .child(div().flex_none().child(name))
                .child(div().flex_1().min_w_0().child(raw(value)))
        });
        let notice = word(NOTICE);
        let link = [word(LINK), word(DONATE)]
            .into_iter()
            .filter(|l| !l.is_empty());
        let link = link.map(|l| div().truncate().text_color(rgb(color)).child(raw(l)));
        column()
            .w_full()
            .p(px(16.0))
            .gap(px(9.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(rgb(0x3a3a3a))
            .bg(rgb(0x0b0b0b))
            .text_color(rgb(0xdddddd))
            .children((!notice.is_empty()).then(|| {
                div()
                    .w_full()
                    .px(px(12.0))
                    .py(px(7.0))
                    .rounded(px(6.0))
                    .bg(rgb(0x3b3310))
                    .text_color(rgb(0xffe48a))
                    .child(raw(notice))
            }))
            .child(
                bold(raw(title))
                    .text_size(px(normal() + 7.0))
                    .text_color(rgb(0xffffff)),
            )
            .child(div().text_color(rgb(0xa3a3a3)).child(raw(under)))
            .child(row().w_full().flex_wrap().gap(px(6.0)).children(bands))
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(110.0))
                    .rounded(px(6.0))
                    .overflow_hidden()
                    .bg(rgb(0x4a0d08))
                    .children(signals),
            )
            .children(spot.map(|(khz, mode)| {
                row()
                    .items_end()
                    .gap(px(8.0))
                    .child(
                        bold(raw(khz))
                            .text_size(px(normal() + 14.0))
                            .text_color(rgb(0xffffff)),
                    )
                    .child(div().pb(px(4.0)).text_color(rgb(0xa3a3a3)).child(raw(mode)))
            }))
            .children(
                Some(word(TEXT))
                    .filter(|t| !t.is_empty())
                    .map(|t| div().w_full().child(raw(t))),
            )
            .children(facts)
            .children(link)
    }

    fn look_part(&self, told: &Value, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let fields = FIELDS.iter().map(|(name, label, _, hint)| {
            let about = match *name {
                LOCATOR => "Only the square, so nobody sees your address",
                COLOR => "Of buttons and links. One that is too dark is made lighter",
                _ => "",
            };
            let field = boxed(270.0, self.field(name, hint, cx));
            let swatch = (*name == COLOR).then(|| {
                div()
                    .flex_none()
                    .size(px(24.0))
                    .rounded(px(6.0))
                    .bg(rgb(page_color(self.text(COLOR))))
            });
            set_line(
                self.label(*label, name, cx),
                about,
                row().flex_none().gap(px(8.0)).children(swatch).child(field),
            )
        });
        let says = sheet("What the page says").children(fields);
        let sees = sheet("This is how visitors see it")
            .child(self.page_preview(told))
            .child(note(
                "A sketch. Show the page at the top opens the real one",
            ));
        vec![beside_each_other(vec![says, sees]).into_any_element()]
    }

    // Address on the internet

    fn address_part(&self, told: &Value, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let page = &self.manage.page;
        let domain = &told["domain"];
        let kept = &told["settings"]["domain"];
        let step = |number: usize, state: Option<bool>, title: &'static str, about: String| {
            let (back, text, sign) = match state {
                Some(true) => (0x4aa657, 0xffffff, "✓".to_string()),
                Some(false) => (hue().transmit, 0xffffff, "!".to_string()),
                None => (hue().button_lit, hue().text, number.to_string()),
            };
            row()
                .w_full()
                .min_h(px(tap(56.0)))
                .py(px(6.0))
                .gap(px(12.0))
                .border_t_1()
                .border_color(rgb(hue().line))
                .child(
                    row()
                        .flex_none()
                        .size(px(26.0))
                        .justify_center()
                        .rounded_full()
                        .bg(rgb(back))
                        .text_color(rgb(text))
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(raw(sign)),
                )
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(bold(title).text_color(rgb(hue().text_strong)))
                        .child(dim(raw(about)).text_size(px(small()))),
                )
        };
        let name = kept["name"].as_str().filter(|n| !n.is_empty());
        let own = ["ipv4", "ipv6"].map(|kind| domain[kind].as_str());
        let own: Vec<&str> = own.into_iter().flatten().collect();
        let problem = |of: &Value| of["problem"].as_str().map(|p| t(p).to_string());
        let certificate = &domain["certificate"];
        let port = told["port"].as_u64().unwrap_or(7389);
        let outside = kept["outside"].as_u64();
        let door = match outside {
            Some(outside) => t(&format!(
                "Port {outside} of the router has to lead to port {port} of the station"
            )),
            None => t(&format!(
                "A port of the router has to lead to port {port} of the station. Not with Cloudflare in front"
            )),
        };
        let far = domain["link"].as_str();
        let (headline, under) = match (told["on"] == true, far) {
            (false, _) => ("The page is off", String::new()),
            (true, Some(far)) => ("Everybody on the internet can listen", far.to_string()),
            (true, None) => (
                "Only who is in your own network can listen",
                self.page_link(told).unwrap_or_default(),
            ),
        };
        let reach = sheet("Who reaches the page")
            .child(two_lines(headline, raw(under)))
            .child(step(
                1,
                name.map(|_| true),
                "A name",
                match name {
                    Some(name) => name.to_string(),
                    None => t("Choose at the right who gives you one, and type it").to_string(),
                },
            ))
            .child(step(
                2,
                match (own.is_empty(), problem(domain)) {
                    (false, _) => Some(true),
                    (true, Some(_)) => Some(false),
                    _ => None,
                },
                "The name leads to your home",
                match (own.is_empty(), problem(domain)) {
                    (false, _) => own.join(", "),
                    (true, Some(problem)) => problem,
                    _ => t("The station keeps it up to date by itself").to_string(),
                },
            ))
            .child(step(3, None, "The door at the router", door.to_string()))
            .child(step(
                4,
                match (certificate["until"].as_f64(), problem(certificate)) {
                    (Some(_), _) => Some(true),
                    (None, Some(_)) => Some(false),
                    _ => None,
                },
                "Encryption",
                match (certificate["until"].as_f64(), problem(certificate)) {
                    (Some(until), _) => {
                        t(&format!("Encrypted, renewed before {}", date_at(until))).to_string()
                    }
                    (None, Some(problem)) => problem,
                    _ => t("The station gets a certificate by itself when it is switched on").to_string(),
                },
            ))
            .child(note(
                "Cannot open a door at the router? Cloudflare in front needs none, and hides the address of your home",
            ));
        let services = SERVICES.iter().enumerate().map(|(i, (word, label, _))| {
            let on = page.service == *word;
            choice(("name service", i), *label, on).on_click(Self::act(cx, move |s| {
                s.manage.page.service = (*word).into();
                // It belongs to the other one.
                s.texts.insert(TOKEN, String::new());
            }))
        });
        let services: Vec<_> = services.collect();
        let site = SERVICES.iter().find(|s| s.0 == page.service);
        let site = site.map_or("", |s| s.2);
        let has_token = kept["has_token"] == true && kept["service"] == page.service;
        let token_hint = if has_token {
            "The station has one"
        } else {
            "From the page of the service"
        };
        let (is_none, is_other) = (page.service == "none", page.service == OTHERS);
        let switches = [
            (
                ENCRYPTED,
                page.encrypted,
                true,
                "With https, by a certificate of Let's Encrypt",
            ),
            ("IPv6", page.ipv6, true, ""),
            (
                HIDDEN,
                page.hidden,
                page.service == CLOUDFLARE,
                "Only with Cloudflare",
            ),
        ];
        let switches = switches.into_iter().enumerate().filter(|(_, s)| s.2);
        let switches = switches.map(|(i, (label, on, _, about))| {
            set_line(
                label,
                about,
                switch(("name switch", i), label, on).on_click(Self::act(cx, move |s| {
                    let page = &mut s.manage.page;
                    match label {
                        ENCRYPTED => page.encrypted = !on,
                        HIDDEN => page.hidden = !on,
                        _ => page.ipv6 = !on,
                    }
                })),
            )
        });
        let switches: Vec<_> = switches.collect();
        let details = sheet(self.label(NAME, NAME, cx))
            .child(
                row()
                    .w_full()
                    .flex_wrap()
                    .gap(px(6.0))
                    .children(services)
                    .children((!site.is_empty()).then(|| {
                        button("get a name", "Get a name", false)
                            .flex_none()
                            .h(px(tap(30.0)))
                            .on_click(Self::act(cx, move |s| s.shared.open = Some(site.into())))
                    })),
            )
            .child(self.field_line("Name", NAME, "", "Such as q0abc.duckdns.org", 230.0, cx))
            .children(is_other.then(|| {
                self.field_line(SERVER, SERVER, "", "Such as dynupdate.no-ip.com", 230.0, cx)
            }))
            .children(is_other.then(|| self.field_line(USER, USER, "", "", 230.0, cx)))
            .children((!is_none).then(|| {
                self.field_line(
                    TOKEN,
                    TOKEN,
                    "It never leaves the station again",
                    token_hint,
                    230.0,
                    cx,
                )
            }))
            .child(self.field_line(OUTSIDE, OUTSIDE, "", "Such as 443", 230.0, cx))
            .children(switches);
        vec![beside_each_other(vec![reach, details]).into_any_element()]
    }

    // Events and kept places

    fn event_line(&self, kind: usize, i: usize, link: Option<&str>, cx: &mut Context<Self>) -> Div {
        let event = &self.manage.page.events[kind][i];
        let name = event["name"].as_str().unwrap_or_default();
        let mut parts = Vec::new();
        match KINDS[kind] {
            "members" => parts.push(t("At any time").to_string()),
            _ => parts.push(told_times(&event["times"])),
        }
        parts.extend(event["frequency"].as_f64().map(|khz| format!("{khz} kHz")));
        let places = event["places"].as_u64().filter(|p| *p > 0);
        parts.extend(places.map(|places| t(&format!("{places} places kept")).to_string()));
        let link = link.zip(event["code"].as_str());
        let link = link.map(|(link, code)| event_link(link, code, event));
        let id = kind * 1000 + i;
        row()
            .w_full()
            .px(px(14.0))
            .gap(px(8.0))
            .rounded(px(8.0))
            .bg(rgb(hue().button))
            .child(two_lines(raw(name), raw(parts.join(" · "))))
            .children(link.map(|link| {
                button(("copy event", id), "Copy link", false)
                    .flex_none()
                    .bg(rgb(hue().panel))
                    .named(format!("Copy link, {}", raw(name)))
                    .on_click(Self::act(cx, move |s| {
                        s.copy = Some(link.clone());
                        s.say("Whoever has this link gets one of the kept places");
                    }))
            }))
            .child(
                button(("remove event", id), "Remove", false)
                    .flex_none()
                    .bg(rgb(hue().panel))
                    .named(format!("Remove {}", raw(name)))
                    .on_click(Self::act(cx, move |s| {
                        let events = &mut s.manage.page.events[kind];
                        if i < events.len() {
                            events.remove(i);
                        }
                    })),
            )
    }

    fn events_part(&self, told: &Value, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (far, near) = self.page_places(told);
        let link = far.or(near);
        let events = self.manage.page.events.iter().enumerate();
        let events = events.flat_map(|(kind, all)| (0..all.len()).map(move |i| (kind, i)));
        let events: Vec<Div> = events
            .map(|(kind, i)| self.event_line(kind, i, link.as_deref(), cx))
            .collect();
        let none = events.is_empty().then(|| {
            note("Nothing is announced. A net, a class or a contest stands on the page with its next time, and visitors go to its frequency with one press")
        });
        let list = sheet(self.label(EVENTS, EVENTS, cx))
            .children(events)
            .children(none)
            .child(note(
                "Places are kept from ten minutes before an event until its end, for those who come with its link",
            ));
        let new = sheet("A new one")
            .child(self.field_line("Name", EVENT, "", "Such as Sunday net", 230.0, cx))
            .child(self.field_line(
                "Times",
                EVENT_TIMES,
                "Without times it is for members, who may come at any time",
                "Such as Sun 09:00-10:30",
                230.0,
                cx,
            ))
            .child(self.field_line(
                "Frequency in kHz",
                EVENT_SPOT,
                "",
                "Such as 7090",
                230.0,
                cx,
            ))
            .child(self.field_line("Kept places", EVENT_PLACES, "", "0", 230.0, cx))
            .child(
                row().w_full().justify_end().pt(px(4.0)).child(
                    button("add event", "Add the event", MAIN)
                        .flex_none()
                        .on_click(Self::act(cx, |s| s.page_typed(EVENT))),
                ),
            );
        vec![beside_each_other(vec![list, new]).into_any_element()]
    }

    // Other websites and stations

    fn sites_part(&self, told: &Value, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let wide = |s: &Self, name: &'static str, hint: &'static str, cx: &mut Context<Self>| {
            column()
                .w_full()
                .gap(px(4.0))
                .pt(px(4.0))
                .child(s.label(name, name, cx))
                .child(s.field(name, hint, cx))
        };
        let sites = sheet("On other websites")
            .child(wide(self, SITES, "Such as club.example 5, school.example", cx))
            .child(note(
                "Only these may show the player and the whole receiver. The number is the most listeners from there at once",
            ))
            .child(wide(
                self,
                FRIENDS,
                "Such as https://hill.example https://valley.example",
                cx,
            ))
            .child(note(
                "Visitors hear the same frequency at the other station with one press",
            ));
        let (far, near) = self.page_places(told);
        let widgets = far.or(near).map(|link| format!("{link}widgets"));
        let pieces = [
            ("Badge", "Name, bands and listeners in a small picture"),
            (
                "Station card",
                "Antenna, bands, listeners and a button to your page",
            ),
            (
                "How lively the bands are",
                "The signals in each band right now",
            ),
            ("Read messages", "FT8, FT4 and Morse code as they arrive"),
            ("Next event", "With the time until then"),
            ("Map", "Whom the station hears, and where it is night"),
            ("Player", "One frequency. Needs the website in the list"),
            ("Receiver", "The whole page. Needs the website in the list"),
        ];
        let pieces = pieces.map(|(name, about)| set_line(name, about, div()));
        let deed = match widgets {
            Some(link) => button("open widgets", "Choose one and copy its code", MAIN)
                .flex_none()
                .named("Widgets")
                .on_click(Self::act(cx, move |s| s.shared.open = Some(link.clone())))
                .into_any_element(),
            None => note("Switch the page on first").into_any_element(),
        };
        let widgets = sheet("Pieces for a website")
            .children(pieces)
            .child(row().w_full().justify_end().pt(px(4.0)).child(deed));
        vec![beside_each_other(vec![sites, widgets]).into_any_element()]
    }

    // Move in

    /// Takes over the settings of another program that shows a radio in the browser.
    fn move_in_card(&self, moving: &Value, cx: &mut Context<Self>) -> Div {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
        let list = |name: &str| moving[name].as_array().cloned().unwrap_or_default();
        let found = moving["program"].as_str().map(|program| {
            let bands = list("bands");
            let has_bands = !bands.is_empty();
            let bands = bands.iter().map(|band| {
                let half = band["width"].as_f64().unwrap_or(0.0) / 2.0;
                let center = band["center"].as_f64().unwrap_or(0.0);
                let ends = format!("{:.0} to {:.0} kHz", center - half, center + half);
                two_lines(
                    raw(text(&band["name"])),
                    format!("{ends}, {}", raw(text(&band["radio"]))),
                )
            });
            let names = moving["labels"].as_u64().filter(|n| *n > 0);
            let notes = list("notes").into_iter().map(|note| {
                let line = text(&note["text"]).replace("{}", &text(&note["with"]));
                dim(line)
            });
            column()
                .w_full()
                .gap(px(6.0))
                .child(dim(format!(
                    "{} in {}",
                    raw(program),
                    raw(text(&moving["file"]))
                )))
                .children(bands)
                .children(names.map(|n| dim(format!("{n} names of frequencies"))))
                .children((moving["has_logo"] == true).then(|| dim("Its logo comes along")))
                .children(notes)
                .children(has_bands.then(|| {
                    row().w_full().child(
                        button("move in", "Take it over and restart", MAIN)
                            .flex_none()
                            .on_click(Self::act(cx, |s| s.ask_to_move_in("move_in"))),
                    )
                }))
        });
        sheet(self.label(MOVE_IN, MOVE_IN, cx))
            .flex_none()
            .child(note(
                "Reads their settings at the computer of the station. Nothing of the other program is changed, so you can go back",
            ))
            .child(
                row()
                    .w_full()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w_0().child(self.field(
                        FOLDER,
                        "Empty looks in the usual places",
                        cx,
                    )))
                    .child(
                        button("look to move in", "Look for it", false)
                            .flex_none()
                            .on_click(Self::act(cx, |s| s.ask_to_move_in("look_to_move_in"))),
                    ),
            )
            .children(found)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn says_what_is_wrong() {
        let good = json!({"settings": {"open": ["amateur"], "band": [{"name": "70 cm", "center": 433405, "width": 2400, "frequency": 433500, "mode": "NFM"}]},
            "listeners": [], "places": 10});
        assert!(problems(&good).is_empty());
        // As a station up to 0.76.0 kept it.
        let mut bad = good.clone();
        bad["settings"]["band"][0]["center"] = json!(1);
        bad["settings"]["open"] = json!([]);
        bad["listeners"] = json!([{}, {}]);
        bad["places"] = json!(2);
        bad["domain"] = json!({"problem": "No answer", "certificate": null});
        assert_eq!(problems(&bad).len(), 4);
        assert!(problems(&json!({"on": true})).is_empty());
    }

    #[test]
    fn every_setting_belongs_to_a_part() {
        let keys: Vec<&str> = PagePart::ALL
            .iter()
            .flat_map(|p| p.keys())
            .copied()
            .collect();
        for (_, _, key, _) in FIELDS {
            assert!(keys.contains(&key), "{key}");
        }
        for (_, key, ..) in NUMBERS {
            assert!(keys.contains(&key), "{key}");
        }
        assert_eq!(page_color("#4f9de0"), 0x4f9de0);
        assert_eq!(page_color("blue"), 0xe6c63c);
    }
}
