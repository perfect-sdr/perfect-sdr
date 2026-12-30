// SPDX-License-Identifier: MPL-2.0

//! The page Connections: the radios that are saved, how the active one is reached, and what several do together.

use gpui::Context;

use super::*;
use crate::dialogs::Item;
use crate::station::Dialog;
use crate::transceiver::garage::{
    ALONE, BACK, FIND, FOLLOWS_IT, LEADS, Light, NAME, ROLE, SHIFT, WHAT, options,
};
use crate::transceiver::setup::{self, CABLE, LAN, PRETEND};
use crate::transceiver::{SWITCH, WAY, send};
use crate::words::prelude::*;
use crate::words::raw;

/// More are hard to look through. Typing another letter makes them fewer.
const MOST: usize = 60;

/// Green and amber are the same in every theme, as everywhere a light means something.
pub(super) fn lamp(light: Light) -> Div {
    let color = match light {
        Light::Off => hue().text_dim,
        Light::Waiting => 0xd9a13a,
        Light::Connected => 0x4caf62,
        Light::Sending => 0xd8483e,
    };
    div()
        .flex_none()
        .size(px(9.0))
        .rounded_full()
        .bg(rgb(color))
}

fn megahertz(hz: Option<f64>) -> Option<String> {
    hz.map(|hz| format!("{} MHz", crate::screen::mhz(hz)))
}

impl Station {
    /// The saved radios beside each other, above every page. Nothing while there is only one.
    /// The question that a radio asks before it is left, above the page.
    pub fn rig_asks(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let asks = self.garage.leaving.is_some();
        asks.then(|| self.ask_to_switch_off(cx).into_any_element())
    }

    /// The radios as buttons in a row, where there is no room for their cards.
    pub fn rig_tabs(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let all = self.radios_shown();
        let asks = self
            .garage
            .leaving
            .is_some()
            .then(|| self.ask_to_switch_off(cx));
        let tabs = (!all.is_empty()).then(|| {
            let add = chip("add a radio", "Add a radio", false)
                .child(icon("plus", 16.0, hue().text))
                .flex_row_reverse()
                .gap(px(tight(6.0)))
                .on_click(Self::act(cx, |s| {
                    let done = s.add_transceiver("");
                    if done.is_ok() {
                        s.open_connections();
                    }
                    s.or_say(done);
                }));
            let all = all.into_iter().map(|radio| {
                let id = radio.id;
                let frequency = megahertz(radio.frequency);
                let about = frequency.clone().unwrap_or_default();
                chip(("radio tab", id as usize), "", radio.is_active)
                    .named(format!(
                        "{}, {}, {about}",
                        raw(&radio.name),
                        radio.light.words()
                    ))
                    .gap(px(tight(7.0)))
                    .max_w_full()
                    .child(lamp(radio.light))
                    .child(div().min_w_0().truncate().child(raw(&radio.name)))
                    .children(frequency)
                    .on_click(Self::act(cx, move |s| s.choose_transceiver(id)))
            });
            wrap(all.chain([add]))
        });
        (tabs.is_some() || asks.is_some()).then(|| {
            column()
                .flex_none()
                .gap(px(tight(8.0)))
                .children(tabs)
                .children(asks)
                .into_any_element()
        })
    }

    fn ask_to_switch_off(&self, cx: &mut Context<Self>) -> Div {
        card()
            .flex_none()
            .child("Switch the radio off as well?")
            .child(wrap([
                chip("switch off too", "Switch off", MAIN)
                    .on_click(Self::act(cx, |s| s.leave_radio(true))),
                chip("only disconnect", "Only disconnect", false)
                    .on_click(Self::act(cx, |s| s.leave_radio(false))),
                chip("stay connected", "Stay connected", false)
                    .on_click(Self::act(cx, |s| s.garage.leaving = None)),
            ]))
    }

    pub(super) fn rig_connections(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut radios = vec![self.saved_radios(cx)];
        let mut way = Vec::new();
        // The window with the settings has the same fields, and one can only be typed into at one place.
        let is_free = !matches!(self.dialog, Some(Dialog::Settings));
        if is_free {
            way.push(self.way_to_radio(cx));
        }
        way.extend(self.setting_up(cx));
        let together = self.radios_together(cx);
        let options = is_free.then(|| self.radio_options(cx));
        if self.rig_width() < wide(900.0) {
            let all = radios.into_iter().chain(way).chain(options);
            let all = all.chain([together]).map(Div::flex_none);
            return all.map(IntoElement::into_any_element).collect();
        }
        radios.push(together);
        radios.extend(options);
        let sides = [radios, way].map(|parts| {
            column()
                .flex_1()
                .min_w_0()
                .gap(px(tight(10.0)))
                .children(parts.into_iter().map(Div::flex_none))
        });
        let both = row()
            .flex_none()
            .items_start()
            .gap(px(tight(10.0)))
            .children(sides);
        vec![both.into_any_element()]
    }

    fn saved_radios(&self, cx: &mut Context<Self>) -> Div {
        let lines = self.radios_shown().into_iter().map(|radio| {
            let (id, on) = (radio.id, radio.is_on);
            let about = [megahertz(radio.frequency), Some(radio.about)];
            let about: Vec<String> = about
                .into_iter()
                .flatten()
                .filter(|a| !a.is_empty())
                .collect();
            let deed = if on { "Disconnect" } else { "Connect" };
            line()
                .child(
                    row()
                        .id(("saved radio", id as usize))
                        .pressed(radio.is_active)
                        .flex_1()
                        .min_w_0()
                        .gap(px(tight(10.0)))
                        .cursor_pointer()
                        .child(lamp(radio.light))
                        .child(two_lines(raw(&radio.name), about.join(", ")))
                        .children(radio.is_active.then(|| dim("Active").flex_none()))
                        .on_click(Self::act(cx, move |s| s.choose_transceiver(id))),
                )
                .child(
                    chip(("connect radio", id as usize), deed, !on)
                        .named(format!("{deed} {}", raw(&radio.name)))
                        .on_click(Self::act(cx, move |s| s.connect_radio(id, !on))),
                )
        });
        let lines: Vec<_> = lines.collect();
        let removing = self.ask_to_remove(cx);
        card()
            .child(self.title("Saved radios", "Saved radios", cx))
            .child(column().children(lines))
            .child(
                self.named_field(NAME, NAME, "Like its model", cx)
                    .max_w(px(wide(460.0))),
            )
            .children(removing)
            .child(wrap([
                chip("add radio", "Add", false).on_click(Self::act(cx, |s| {
                    let done = s.add_transceiver("");
                    s.or_say(done);
                })),
                chip("copy radio", "Copy", false).on_click(Self::act(cx, |s| {
                    let done = s.copy_transceiver();
                    s.or_say(done);
                })),
                chip("remove radio", "Remove", false).on_click(Self::act(cx, |s| {
                    s.garage.removing = Some(s.garage.number());
                })),
            ]))
    }

    /// Asks before a radio is deleted.
    pub(super) fn ask_to_remove(&self, cx: &mut Context<Self>) -> Option<Div> {
        self.garage.removing.map(|id| {
            let name = self.radios_shown().into_iter().find(|r| r.id == id);
            let name = name.map(|r| r.name).unwrap_or_default();
            column()
                .gap(px(tight(8.0)))
                .child(format!(
                    "Delete {} with its settings and its password?",
                    raw(&name)
                ))
                .child(wrap([
                    chip("delete radio", "Delete", MAIN)
                        .on_click(Self::act(cx, move |s| s.remove_transceiver(id))),
                    chip("keep radio", "Keep the radio", false)
                        .on_click(Self::act(cx, |s| s.garage.removing = None)),
                ]))
        })
    }

    /// How the active radio is reached.
    fn way_to_radio(&self, cx: &mut Context<Self>) -> Div {
        let way = self.option(WAY);
        let mut parts = card()
            .child(self.title("How it is connected", WAY, cx))
            .child(self.option_chips(WAY, cx));
        if [CABLE, LAN, PRETEND].contains(&way) {
            parts = parts.child(self.choose_model(cx));
        }
        // The rest is the same as in the settings.
        let left = [
            "Active radio",
            SWITCH,
            WAY,
            setup::MODEL,
            crate::transceiver::FOLLOW,
        ];
        let items = setup::items(way).into_iter();
        let items = items
            .take_while(|(_, item)| !matches!(item, Item::Heading))
            .filter(|(name, _)| !left.contains(name));
        let items =
            items.filter(|(name, _)| !name.contains("atellite") && !name.contains("pectrum"));
        parts = parts.children(self.rig_settings(items.collect(), cx));
        if way == CABLE {
            parts = parts.child(self.finding(cx));
        }
        parts
            .child(dim(setup::note(way)).text_size(px(small())))
            .child(dim(self.transceiver_words()))
    }

    /// Settings as this screen shows them. Choices are chips, which find room on a phone too.
    pub(super) fn rig_settings(
        &self,
        items: Vec<(&'static str, Item)>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut all = Vec::new();
        for (name, item) in items {
            match item {
                Item::Options => all.push(
                    column()
                        .flex_none()
                        .gap(px(tight(6.0)))
                        .child(self.label(name, name, cx))
                        .child(self.option_chips(name, cx))
                        .into_any_element(),
                ),
                item => all.extend(self.setting_rows(vec![(name, item)], cx)),
            }
        }
        all
    }

    /// Maker, then model. What is typed looks at all makers.
    pub(super) fn choose_model(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.option(setup::MODEL);
        let typed = self.text(FIND).trim().to_lowercase();
        let models = setup::models_by_maker();
        let mut makers: Vec<&'static str> = models.iter().map(|m| m.0).collect();
        makers.dedup();
        let of_chosen = models.iter().find(|m| m.1 == chosen).map(|m| m.0);
        // The makers and their models are only there for those who want to look around.
        let looking = self.garage.maker.is_some();
        let maker = self.garage.maker;
        let words: Vec<&str> = typed.split_whitespace().collect();
        let plain = |text: &str| text.to_lowercase().replace('-', "");
        let fits = |m: &&(&'static str, &'static str)| match typed.is_empty() {
            true => maker == Some(m.0),
            false => words.iter().all(|w| plain(m.1).contains(&plain(w))),
        };
        let found: Vec<_> = models.iter().filter(fits).collect();
        let more = found.len().saturating_sub(MOST);
        let is_none = found.is_empty() && !typed.is_empty();
        let look = (typed.is_empty() && !looking).then(|| {
            chip("all models", "All models", false).on_click(Self::act(cx, move |s| {
                s.garage.maker = Some(of_chosen.unwrap_or(""))
            }))
        });
        let makers = (typed.is_empty() && looking).then(|| {
            wrap(makers.into_iter().map(|name| {
                let label = if name.is_empty() {
                    "Others".into()
                } else {
                    raw(name)
                };
                chip(
                    SharedString::from(format!("maker {name}")),
                    label,
                    maker == Some(name),
                )
                .on_click(Self::act(cx, move |s| s.garage.maker = Some(name)))
            }))
        });
        let shown = found.into_iter().take(MOST).map(|(maker, title)| {
            let (maker, title) = (*maker, *title);
            // The maker is already said.
            let short = title.strip_prefix(maker).unwrap_or(title).trim();
            let label = if typed.is_empty() { short } else { title };
            chip(
                SharedString::from(format!("model {title}")),
                label,
                title == chosen,
            )
            .named(title)
            .max_w_full()
            .on_click(Self::act(cx, move |s| {
                s.set_option(setup::MODEL, title);
                let _ = maker;
                s.garage.maker = None;
                s.texts.insert(FIND, String::new());
                s.editing = None;
            }))
        });
        let shown: Vec<_> = shown.collect();
        column()
            .gap(px(tight(8.0)))
            .child(
                row()
                    .gap(px(tight(8.0)))
                    .child(self.label("Your radio", setup::MODEL, cx))
                    .child(bold(chosen).min_w_0().truncate()),
            )
            .child(
                self.named_field(FIND, FIND, "7300", cx)
                    .max_w(px(wide(460.0))),
            )
            .children(look)
            .children(makers)
            .child(wrap(shown))
            .children((more > 0).then(|| dim(format!("(and {more} more)"))))
            .children(is_none.then(|| dim("No model is called like that")))
    }

    pub(super) fn finding(&self, cx: &mut Context<Self>) -> Div {
        let button = match self.is_finding() {
            true => chip("stop finding", "Stop looking", false)
                .on_click(Self::act(cx, Self::stop_finding)),
            false => chip("find radio", "Find my radio", false).on_click(Self::act(cx, |s| {
                let done = s.find_transceiver();
                s.or_say(done);
            })),
        };
        let progress = self.garage.progress.as_ref();
        let tried = progress.into_iter().flat_map(|p| &p.tried);
        let tried =
            tried.map(|t| dim(format!("{}: {}", raw(&t.port), t.why)).text_size(px(small())));
        let tried: Vec<_> = tried.collect();
        column()
            .gap(px(tight(6.0)))
            .child(
                row()
                    .gap(px(tight(8.0)))
                    .child(button)
                    .children(self.info("Find my radio", cx)),
            )
            .children(self.finding_words())
            .children(tried)
    }

    /// What has to be chosen in the menu of the radio.
    pub(super) fn setting_up(&self, cx: &mut Context<Self>) -> Option<Div> {
        if ![CABLE, LAN, PRETEND].contains(&self.option(WAY)) {
            return None;
        }
        let note = setup::note_about(self.option(setup::MODEL))?;
        let menu = note.menu.iter().map(|(name, value)| {
            column()
                .child(raw(name))
                .child(bold(raw(value)).text_color(rgb(hue().text_strong)))
        });
        let menu: Vec<_> = menu.collect();
        Some(
            card()
                .child(self.title("Set up your radio", "Set up your radio", cx))
                .child(note.cable)
                .children((!menu.is_empty()).then(|| {
                    column()
                        .gap(px(tight(6.0)))
                        .child(above("In the menu of the radio"))
                        .children(menu)
                }))
                .children(note.more.iter().map(|text| dim(*text))),
        )
    }

    fn radio_options(&self, cx: &mut Context<Self>) -> Div {
        let mut items = options(self.option(WAY));
        items.extend([
            (send::ALLOWED, Item::Check),
            (setup::KEYING, Item::Options),
            (setup::KEY_PORT, Item::Text("The same port")),
        ]);
        card()
            .child(bold("Options"))
            .children(self.rig_settings(items, cx))
            .child(wrap([
                chip("transceiver settings", "All settings", false)
                    .on_click(Self::act(cx, |s| s.open_settings("Transceiver"))),
                chip("keyer settings", crate::transceiver::KEYER, false)
                    .on_click(Self::act(cx, |s| {
                        s.open_settings(crate::transceiver::keyer::PAGE)
                    })),
            ]))
    }

    /// Radios that go to the same frequency.
    pub(super) fn radios_together(&self, cx: &mut Context<Self>) -> Div {
        let part = card().child(self.title("Several radios together", ROLE, cx));
        if self.radios_shown().len() < 2 {
            return part.child(dim(
                "Add a second radio to keep both on the same frequency.",
            ));
        }
        let role = self.option(ROLE);
        let words = match role {
            ALONE => "This radio does not care about the others.",
            LEADS => "The radios that follow go where this one is.",
            _ => "This radio goes where the leading one is.",
        };
        let mut items = Vec::new();
        if role == FOLLOWS_IT {
            items.extend([
                (WHAT, Item::Options),
                (SHIFT, Item::Text("0")),
                (BACK, Item::Check),
            ]);
        }
        let own = Some(self.transceiver_name());
        part.children(own.map(|name| bold(raw(name))))
            .child(self.option_chips(ROLE, cx))
            .child(dim(words))
            .children(self.rig_settings(items, cx))
    }
}
