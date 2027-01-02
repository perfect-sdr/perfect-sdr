// SPDX-License-Identifier: MPL-2.0

//! The settings: all pages on the left, the chosen one beside them.

use gpui::{Context, Div, div, px, rgb};

use super::*;
use crate::dialogs::{Item, items};
use crate::phone::tools::SETTINGS;
use crate::phone::{NEW, PORT, shown_address};
use crate::shared::Shared;
use crate::shared::aims::Aim;
use crate::words::{prelude::*, raw};
use crate::{config, shared, sound_card, themes, usb};
use perfect_sdr_engine::is_remote;

/// Up to so many choices stand beside each other. More are in a list.
const FEW: usize = 5;

impl Station {
    pub(super) fn settings_screen(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if desk() {
            return self.desk_settings(cx);
        }
        let narrow = self.is_upright() || self.window.0 < wide(1250.0);
        let mut lines: Vec<AnyElement> = Vec::new();
        for (group, pages) in SETTINGS {
            lines.push(above(group).pt(px(tight(9.0))).into_any_element());
            for (name, page) in pages {
                let (name, page) = (*name, *page);
                // It is on its screen.
                if crate::set_up::is_on_screen(page) {
                    continue;
                }
                let on = self.page == page;
                let value = match page {
                    "Radios" => match self.connected_radios() {
                        0 => "None".to_string(),
                        n => format!("{n} connected"),
                    },
                    page => self.setting_value(page),
                };
                lines.push(
                    line()
                        .id(name)
                        .px(px(tight(10.0)))
                        .min_h(px(tight(42.0)))
                        .py(px(tight(3.0)))
                        .cursor_pointer()
                        .when(on, |d| d.bg(rgb(hue().button)).rounded(px(tight(10.0))))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(match (page, narrow) {
                                    // The narrow list has no room for more.
                                    ("Radios", true) => "Radios".into(),
                                    ("Radios", false) => "Radios and correction".into(),
                                    _ => Self::page_label(name),
                                }),
                        )
                        .child(dim(format!("{value} {MORE}")).flex_none())
                        .on_click(Self::act(cx, move |s| {
                            s.page = page;
                            s.editing = None;
                        }))
                        .into_any_element(),
                );
            }
        }
        lines.push(
            self.set_up_links(cx)
                .px(px(tight(10.0)))
                .pt(px(tight(14.0)))
                .into_any_element(),
        );
        let list = column()
            .id("settings pages")
            .pr(px(tight(14.0)))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(lines);
        let title = |text: SharedString, size: f32| {
            bold(text)
                .flex_none()
                .text_size(px(size))
                .line_height(px(size * 1.25))
                .text_color(rgb(hue().text_strong))
        };
        let name = SETTINGS
            .iter()
            .flat_map(|g| g.1)
            .find(|p| p.1 == self.page)
            .map_or(self.page, |p| p.0);
        let name = if self.page == "Radios" {
            "Radios and correction"
        } else {
            name
        };
        let content = match self.page {
            "Radios" => self.radio_settings(cx),
            "Display" => self.look_settings(cx),
            page => self.setting_rows(items(page, self.way(page)), cx),
        };
        let note = self.setting_note();
        let page = column()
            .id("settings page")
            .pr(px(tight(14.0)))
            .flex_1()
            .min_h_0()
            .gap(px(tight(4.0)))
            .overflow_y_scroll()
            .children(content)
            .when(!note.is_empty(), |d| {
                d.child(dim(note).pt(px(tight(10.0))).pb(px(tight(6.0))))
            });
        let page = self.scrolls(self.page, page, cx);
        let width = match narrow {
            true => 300.0,
            false => 330.0,
        };
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .py(px(tight(12.0)))
            .gap(px(tight(10.0)))
            .child(
                card()
                    .flex_none()
                    .w(px(width))
                    .min_h_0()
                    .gap(px(0.0))
                    .child(title("Settings".into(), 26.0))
                    .child(self.scrolls("settings pages", list, cx)),
            )
            .child(
                card()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .px(px(tight(26.0)))
                    .py(px(tight(20.0)))
                    .child(title(name.into(), 22.0))
                    .child(page),
            );
        vec![body.into_any_element()]
    }

    pub(super) fn setting_rows(
        &self,
        items: Vec<(&'static str, Item)>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let rows = items.into_iter().map(|(name, item)| match item {
            Item::Heading => above(name).pt(px(tight(12.0))).into_any_element(),
            Item::Check => self.switch_row(name, name, cx).into_any_element(),
            Item::Text(empty) => div()
                .flex_none()
                .py(px(tight(6.0)))
                .max_w(px(wide(460.0)))
                .child(self.named_field(name, name, empty, cx))
                .into_any_element(),
            Item::Options => self.option_setting(name, cx),
            Item::Slide(slider) => {
                let value = self.slider_words(slider);
                self.slide_row(name, slider, value, cx).into_any_element()
            }
            Item::State(words, deed) => line()
                .child(two_lines_with(self.label(name, name, cx), words(self)))
                .children(deed(self).map(|(label, run)| {
                    chip(SharedString::from(format!("{name} {label}")), label, false)
                        .named(format!("{name}, {label}"))
                        .h(px(tight(44.0)))
                        .on_click(Self::act(cx, run))
                }))
                .into_any_element(),
            Item::Fact(text) => line().child(two_lines(name, text)).into_any_element(),
            Item::Info(text) => line()
                .child(self.label(name, name, cx).flex_1())
                .child(dim(text))
                .into_any_element(),
            Item::Own(draw) => self.wide_setting(name, draw(self, cx), cx),
            Item::Devices => self.wide_setting(name, self.device_list(name, cx), cx),
            Item::Ports(empty) => self.wide_setting(name, self.port_list(name, empty, cx), cx),
            Item::Callsigns => column()
                .flex_none()
                .py(px(tight(8.0)))
                .gap(px(tight(8.0)))
                .child(self.label(name, name, cx))
                .child(self.callsign_list(cx))
                .into_any_element(),
            Item::Keyer => self.wide_setting(name, self.keyer_panel(cx), cx),
            Item::Stations => self.wide_setting(name, self.station_list(cx), cx),
            Item::Ways => self.wide_setting(name, self.way_list(cx), cx),
            Item::Steps => self.wide_setting(name, self.way_steps(), cx),
            Item::Callbooks | Item::CallbookTest => column()
                .flex_none()
                .py(px(tight(8.0)))
                .gap(px(tight(8.0)))
                .child(self.label(name, name, cx))
                .child(match item {
                    Item::Callbooks => self.callbook_list(cx),
                    _ => self.callbook_test(cx),
                })
                .into_any_element(),
            Item::Bands => self.wide_setting(name, self.band_layouts(cx), cx),
            Item::Corrections => self.wide_setting(name, self.corrections(cx), cx),
            Item::Ramp => self.wide_setting(name, self.ramp_editor(cx).max_w(px(560.0)), cx),
            Item::Part(part) => self.wide_setting(name, part(self, cx).w_full(), cx),
            Item::Level(meter) => line()
                .child(self.label(name, name, cx).flex_1())
                .child(meter(self))
                .into_any_element(),
        });
        rows.collect()
    }

    fn wide_setting(&self, name: &'static str, control: Div, cx: &mut Context<Self>) -> AnyElement {
        column()
            .flex_none()
            .py(px(tight(8.0)))
            .gap(px(tight(8.0)))
            .border_b_1()
            .border_color(rgb(hue().line))
            .child(self.label(name, name, cx))
            .child(row().child(control))
            .into_any_element()
    }

    /// A choice: beside each other if there are only a few, otherwise in a list.
    fn option_setting(&self, name: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let key = if name == "Waterfall colors" {
            "Colors"
        } else {
            name
        };
        let all = Self::entries(key);
        let letters: usize = all.iter().map(|o| o.chars().count()).sum();
        if all.len() > FEW || letters > 44 {
            return self.option_row(name, key, cx).into_any_element();
        }
        column()
            .flex_none()
            .py(px(tight(6.0)))
            .gap(px(tight(6.0)))
            .child(
                self.label(name, name, cx)
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim)),
            )
            .child(row().child(self.option_segments(key, cx)))
            .into_any_element()
    }

    // Radios

    /// Without recordings that are played, and radios that do not answer.
    pub(super) fn connected_radios(&self) -> usize {
        let works = |r: &&Radio| r.device != PLAYED && r.problem().is_none();
        self.radios.iter().filter(works).count()
    }

    pub(super) fn radio_settings(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows: Vec<AnyElement> = Vec::new();
        for radio in &self.radios {
            if radio.device == PLAYED {
                continue;
            }
            let device = radio.device;
            let kind = match () {
                () if radio.is_sample() => "Sample signals".to_string(),
                () if usb::is_address(self.address(device)) => "USB".to_string(),
                () if let Some((_, kind)) = sound_card::name_of(self.address(device)) => {
                    kind.to_string()
                }
                () if is_remote(self.address(device)) => {
                    format!("Remote station, {}", shown_address(self.address(device)))
                }
                () => shown_address(self.address(device)),
            };
            let kind = match crate::tried::is_untried_radio(self.address(device)) {
                true if !radio.is_sample() => format!("{kind}, experimental"),
                _ => kind,
            };
            let range = radio
                .range()
                .map_or(DEVICES[device].range.to_string(), |(low, high)| {
                    format!("{} to {} MHz", low / 1e6, high / 1e6)
                });
            let about = match radio.problem() {
                Some(problem) => format!("{kind}, {problem}"),
                None => format!("{kind}, {range}, {}", DEVICES[device].can.to_lowercase()),
            };
            rows.push(
                line()
                    .min_h(px(tight(58.0)))
                    .child(square(radio.color(), 13.0).rounded(px(tight(3.0))))
                    .child(two_lines(self.radio_title(radio), about))
                    .children(self.change_radio(("change radio", device), self.address(device), cx))
                    .child(
                        chip(("disconnect", device), "Disconnect", false)
                            .h(px(tight(44.0)))
                            .on_click(Self::act(cx, move |s| s.disconnect(device))),
                    )
                    .into_any_element(),
            );
        }
        if rows.is_empty() {
            rows.push(
                dim("No radio is connected.")
                    .py(px(tight(8.0)))
                    .into_any_element(),
            );
        }
        rows.extend(self.radio_offers(cx));
        rows.push(
            row()
                .flex_none()
                .py(px(tight(10.0)))
                .child(
                    chip("add a radio", "", false)
                        .h(px(tight(44.0)))
                        .gap(px(tight(8.0)))
                        .child(icon("plus", wide(20.0), hue().text))
                        .child("Add a radio")
                        .on_click(Self::act(cx, |s| s.tablet.open(Sheet::AddRadio))),
                )
                .child(self.shared_button(cx).ml(px(tight(10.0))))
                .into_any_element(),
        );
        rows.push(
            line()
                .id("remote access")
                .min_h(px(tight(58.0)))
                .cursor_pointer()
                .child(two_lines(
                    crate::remote::PAGE,
                    "A radio at home, used from anywhere",
                ))
                .child(dim(MORE).flex_none())
                .on_click(Self::act(cx, |s| {
                    s.give_up();
                    s.show_remote();
                }))
                .into_any_element(),
        );
        if desk() {
            return rows;
        }
        rows.push(
            above("When the app starts")
                .pt(px(tight(9.0)))
                .into_any_element(),
        );
        rows.extend(self.setting_rows(items("Radios", ""), cx));
        rows
    }

    /// Radios that can be connected with one touch: those that were used before, and the made-up ones.
    fn radio_offers(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let offer = |name: String, about: String| {
            line()
                .min_h(px(tight(58.0)))
                .child(square(hue().mark, 13.0).rounded(px(tight(3.0))))
                .child(two_lines(name, about))
        };
        let before = self.addresses_before().into_iter().enumerate();
        let mut rows: Vec<_> = before
            .map(|(i, (address, about))| {
                let gone = address.clone();
                let name = match usb::is_address(&address) {
                    true => usb::describe(&address).0.to_string(),
                    false => match sound_card::name_of(&address) {
                        Some((name, _)) => name.to_string(),
                        None => shown_address(&address),
                    },
                };
                offer(name, about)
                    .children(self.change_radio(("change", i), &address, cx))
                    .child(
                        round(("forget", i), "trash", false)
                            .bg(gpui::transparent_black())
                            .on_click(Self::act(cx, move |s| s.forget_address(&gone))),
                    )
                    .child(
                        chip(("used", i), "Connect", false)
                            .h(px(tight(44.0)))
                            .on_click(Self::act(cx, move |s| s.connect_again(&address))),
                    )
                    .into_any_element()
            })
            .collect();
        for (i, found) in self.offered_stations().into_iter().enumerate() {
            let shown = shown_address(&found.address);
            let shown = shown.trim_start_matches("station://");
            rows.push(
                offer(
                    found.name,
                    format!("Remote station in this network, {shown}"),
                )
                .child(
                    chip(("offered station", i), "Connect", false)
                        .h(px(tight(44.0)))
                        .on_click(Self::act(cx, move |s| s.take_station(&found.address))),
                )
                .into_any_element(),
            );
        }
        if self.offers_sound_card() {
            let about = "If a transceiver is your only radio".to_string();
            rows.push(
                offer(sound_card::LABEL.into(), about)
                    .child(
                        chip("sound card", "Use", false)
                            .named(sound_card::USE)
                            .h(px(tight(44.0)))
                            .on_click(Self::act(cx, Self::press_sound_card)),
                    )
                    .into_any_element(),
            );
        }
        for (device, known) in DEVICES.iter().enumerate().take(PLAYED) {
            if known.sample.is_none() || !self.samples || self.radio(device).is_some() {
                continue;
            }
            let name = format!("Sample signals, {}", known.name);
            rows.push(
                offer(name, "To look around without a radio".into())
                    .child(
                        chip(("connect", device), "Connect", false)
                            .h(px(tight(44.0)))
                            .on_click(Self::act(cx, move |s| {
                                s.connect(device);
                                s.tablet.sheet = None;
                            })),
                    )
                    .into_any_element(),
            );
        }
        if !self.radios.iter().any(Radio::is_sample) && !self.samples {
            let about = "To look around without a radio".to_string();
            rows.push(
                offer("Sample signals".into(), about)
                    .child(
                        chip("samples", "Connect", false)
                            .h(px(tight(44.0)))
                            .on_click(Self::act(cx, |s| {
                                s.samples = true;
                                s.connect_samples();
                                s.tablet.sheet = None;
                            })),
                    )
                    .into_any_element(),
            );
        }
        rows
    }

    /// Only radios on the network have an address to change.
    fn change_radio(
        &self,
        id: (&'static str, usize),
        address: &str,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        config::host_and_port(address)?;
        let address = address.to_string();
        let button = chip(id, "Edit", false).h(px(tight(44.0)));
        Some(button.on_click(Self::act(cx, move |s| s.begin_change(&address))))
    }

    /// The address and the port of a radio.
    fn address_fields(&self, cx: &mut Context<Self>) -> Div {
        row()
            .items_stretch()
            .gap(px(tight(10.0)))
            .child(
                self.named_field("Address", NEW, "Such as 192.168.1.20", cx)
                    .flex_grow(3.0)
                    .flex_basis(px(wide(10.0))),
            )
            .child(self.named_field("Port", PORT, "1234", cx).flex_1())
    }

    pub(super) fn edit_radio_sheet(&self, cx: &mut Context<Self>) -> Div {
        let head = row()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(headline("Edit the radio").flex_1())
            .child(
                chip("cancel", "Cancel", false)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, Self::end_change)),
            )
            .child(
                chip("save", "Save", MAIN)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, Self::connect_typed)),
            );
        column()
            .child(head)
            .child(dim(
                "The radio keeps its settings. If it is in use, it is connected again.",
            ))
            .child(self.address_fields(cx))
    }

    pub(super) fn add_radio_sheet(&self, cx: &mut Context<Self>) -> Div {
        let attempt = self.radio_attempt();
        let label = match attempt {
            Some(None) => "Connecting",
            _ => "Connect",
        };
        let head = row()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(headline("Add a radio").flex_1())
            .child(
                chip("cancel", "Cancel", false)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, |s| {
                        s.give_up();
                        s.tablet.sheet = None;
                        s.editing = None;
                    })),
            )
            .child(
                chip("connect", label, MAIN)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, Self::connect_typed)),
            );
        let typed = self.text(NEW);
        let tried = self.phone.connecting.map_or("", |d| self.address(d));
        let is_rtl_tcp = !typed.contains("://") && !sound_card::is_address(tried);
        let problem = attempt.flatten().map(|problem| {
            // Some are questions already.
            let end = if problem.ends_with(['?', '.']) {
                ""
            } else {
                "."
            };
            let check = match is_rtl_tcp {
                true => " Check that rtl_tcp is running and the address is right.",
                false => "",
            };
            div()
                .text_color(rgb(hue().transmit_text))
                .child(format!("{problem}{end}{check}"))
        });
        let offers = self.radio_offers(cx);
        column()
            .child(head)
            .child(dim(crate::phone::KINDS))
            .child(self.address_fields(cx))
            .children(problem)
            .child(row().gap(px(tight(10.0))).child(self.shared_button(cx)))
            .when(!offers.is_empty(), |d| {
                d.child(above("Used before"))
                    .child(column().children(offers))
            })
    }

    /// Leads to the radios that others share.
    fn shared_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        chip("public radios", "", false)
            .h(px(tight(44.0)))
            .gap(px(tight(8.0)))
            .child(icon("radio", wide(20.0), hue().text))
            .child("Public radios")
            .on_click(Self::act(cx, |s| {
                s.give_up();
                s.editing = None;
                s.tablet.open(Sheet::SharedRadios);
                s.load_shared();
            }))
    }

    pub(super) fn shared_radios_sheet(&self, cx: &mut Context<Self>) -> Div {
        let shut = Self::act(cx, |s| {
            s.give_up();
            s.tablet.sheet = None;
            s.editing = None;
        });
        let done = match desk() {
            true => close("done").on_click(shut),
            false => chip("done", "Done", false).on_click(shut),
        };
        let head = row()
            .flex_none()
            .gap(px(tight(10.0)))
            .child(headline("Public radios").flex_1())
            .child(done);
        let aim = self.directory.aim;
        let aims = Aim::ALL.map(|a| {
            chip(a.label(), a.label(), a == aim)
                .on_click(Self::act(cx, move |s| s.directory.aim = a))
        });
        let near = self.directory.by_distance;
        let order = [("Best first", false), ("Nearest first", true)].map(|(label, by_distance)| {
            chip(label, label, near == by_distance).on_click(Self::act(cx, move |s| {
                s.directory.by_distance = by_distance
            }))
        });
        let found = self.shared_radios(self.text(shared::FIND), aim);
        let nothing =
            found.is_empty() && !self.directory.is_loading() && self.directory.problem.is_none();
        let cards = found.into_iter().take(shared::MOST).enumerate();
        let cards: Vec<_> = cards
            .map(|(i, radio)| self.shared_card(i, radio, cx))
            .collect();
        column()
            .child(head)
            .child(wrap(aims))
            .child(aim.about())
            .child(
                row()
                    .flex_none()
                    .items_end()
                    .gap(px(tight(10.0)))
                    .child(
                        self.named_field(
                            "Look for",
                            shared::FIND,
                            "A frequency in MHz, a word or a grid square",
                            cx,
                        )
                        .flex_1()
                        .min_w_0(),
                    )
                    .children(order),
            )
            .child(above(self.directory_words()))
            .children(nothing.then(|| div().child(aim.nothing())))
            .child(column().gap(px(tight(10.0))).children(cards))
            .child(dim(shared::ABOUT).text_size(px(small())))
    }

    /// A public radio with everything that helps to choose.
    fn shared_card(&self, index: usize, radio: &Shared, cx: &mut Context<Self>) -> Div {
        let (address, aim) = (radio.address.clone(), self.directory.aim);
        let (label, problem) = self.shared_attempt(radio);
        let is_best = index == 0 && aim != Aim::All && !self.directory.by_distance;
        let lit = if is_best { MAIN } else { Lit::No };
        let facts = self.shared_facts(radio);
        let across = if self.window.0 < wide(900.0) { 2 } else { 3 };
        let facts = facts.into_iter().enumerate().map(|(n, (name, value))| {
            column()
                .id(("shared fact", 100 * index + n))
                .child(dim(name).text_size(px(small())))
                .child(div().w_full().truncate().child(value))
        });
        card()
            .flex_none()
            .child(
                row()
                    .gap(px(tight(12.0)))
                    .child(
                        bold(raw(&radio.name))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(hue().text_strong)),
                    )
                    .child(
                        chip(("connect shared", index), label, lit)
                            .on_click(Self::act(cx, move |s| s.connect_shared_for(&address, aim))),
                    ),
            )
            .children(problem.map(|p| div().text_color(rgb(hue().transmit_text)).child(p)))
            .child(columns_apart(across, 16.0, facts.collect::<Vec<_>>()))
    }

    // Appearance

    pub(super) fn look_settings(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let chosen = self.option("Theme");
        let cards = themes::names().into_iter().map(|name| {
            let look = themes::sample(name);
            let on = name == chosen;
            let bar = |part: f32, color: u32| {
                div()
                    .h(px(tight(4.0)))
                    .w(gpui::relative(part))
                    .mb(px(tight(6.0)))
                    .bg(rgb(color))
            };
            column()
                .id(name)
                .h(px(tight(104.0)))
                .p(px(tight(10.0)))
                .justify_end()
                .rounded(px(tight(12.0)))
                .border_2()
                .border_color(rgb(if on { hue().selected } else { hue().line }))
                .bg(rgb(look.color.panel))
                .cursor_pointer()
                .child(bar(0.7, look.color.slider))
                .child(bar(0.45, look.radios[0]).mb(px(tight(12.0))))
                .child(
                    bold(name)
                        .truncate()
                        .text_size(px(small()))
                        .text_color(rgb(look.color.text_strong)),
                )
                .on_click(Self::act(cx, move |s| s.set_option("Theme", name)))
        });
        let across = if self.window.0 < wide(900.0) { 3 } else { 4 };
        let cards = columns(across, cards.collect::<Vec<_>>());
        let pairs = [
            (
                self.option_row("Smoothing", "Smoothing", cx),
                self.switch_row("Peak hold", "Peak hold", cx),
            ),
            (
                self.option_row("Level range", "Level range", cx),
                self.switch_row("Persistence", "Persistence", cx),
            ),
            (
                self.option_row("Speed", "Speed", cx),
                self.switch_row("Signal names", "Signal names", cx),
            ),
            (
                self.option_row("Bandwidth", "Bandwidth", cx),
                self.switch_row("Band plan", "Band plan", cx),
            ),
            (
                self.option_row("Resolution", "Resolution", cx),
                self.switch_row("Level scale", "Level scale", cx),
            ),
            (
                self.option_row("Window", "Window", cx),
                self.switch_row("Navigator", "Navigator", cx),
            ),
        ];
        let pairs = pairs.into_iter().map(|(left, right)| {
            row()
                .flex_none()
                .items_stretch()
                .gap(px(tight(40.0)))
                .child(left.flex_1().min_w_0())
                .child(right.flex_1().min_w_0())
        });
        vec![
            row()
                .flex_none()
                .justify_between()
                .child(
                    self.label("Theme", "Theme", cx)
                        .text_color(rgb(hue().text_dim)),
                )
                .child(
                    chip("theme folder", "Open theme folder", false)
                        .on_click(Self::act(cx, |s| s.open_themes = true)),
                )
                .into_any_element(),
            cards.into_any_element(),
            above("Signal").pt(px(tight(12.0))).into_any_element(),
            self.option_chips("Signal display", cx).into_any_element(),
            above("Waterfall").pt(px(tight(8.0))).into_any_element(),
            self.option_chips("Colors", cx).into_any_element(),
            column()
                .flex_none()
                .pt(px(tight(6.0)))
                .children(pairs)
                .into_any_element(),
            self.switch_row("3D waterfall", "3D view", cx)
                .into_any_element(),
            above("My layouts").pt(px(tight(10.0))).into_any_element(),
            self.layout_list(cx).px(px(0.0)).into_any_element(),
        ]
    }
}

/// A name with an info button, and something smaller below it.
fn two_lines_with(name: Div, about: String) -> Div {
    column()
        .flex_1()
        .min_w_0()
        .child(name)
        .when(!about.is_empty(), |d| {
            d.child(
                dim(about)
                    .text_size(px(small()))
                    .line_height(px(wide(18.0))),
            )
        })
}
