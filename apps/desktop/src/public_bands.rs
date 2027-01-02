// SPDX-License-Identifier: MPL-2.0

//! The bands of a public page: a list with the receiver that gives each, everything one band can be told, and the card that
//! adds several at once. A receiver has one band at a time, so the bands of one receiver take turns.

use gpui::{AnyElement, Context, Div, SharedString, div, px, rgb};
use serde_json::{Value, json};

use crate::manage_kit::*;
use crate::public_page::*;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::{raw, t};

/// The modes a band can begin with, as the station calls them.
const MODES: [&str; 6] = ["LSB", "USB", "CW", "AM", "NFM", "WFM"];
/// The widths that are offered, in kHz. The station takes others too.
const WIDTHS: [u32; 5] = [240, 480, 960, 1920, 2400];
/// The fields of the chosen band, and what each is called at the station.
const BAND_FIELDS: [(&str, &str); 9] = [
    (BAND_NAME, "name"),
    (START, "frequency"),
    (MIDDLE, "center"),
    (BAND_WIDTH, "width"),
    (BAND_TIMES, "times"),
    (BAND_GAIN, "gain"),
    (BAND_PPM, "correction_ppm"),
    (BAND_ANTENNA, "antenna"),
    (BAND_METER, "meter"),
];

/// What a band is called in the list.
fn band_name(band: &Value) -> String {
    match band["name"].as_str().filter(|n| !n.trim().is_empty()) {
        Some(name) => name.into(),
        None => match band["center"].as_f64() {
            Some(center) => format!("{} MHz", center / 1e3),
            None => "?".into(),
        },
    }
}

/// "143.8 to 146.2 MHz" of a band.
fn band_ends(band: &Value) -> Option<String> {
    let center = band["center"].as_f64()?;
    let half = band["width"].as_f64().unwrap_or(960.0) / 2.0;
    let mhz = |khz: f64| {
        let text = format!("{:.3}", khz / 1e3);
        let text = text.trim_end_matches('0').trim_end_matches('.');
        text.to_string()
    };
    Some(format!(
        "{} – {} MHz",
        mhz(center - half),
        mhz(center + half)
    ))
}

/// All of `BAND_KEYS`, so that nothing of a band that stood at this place before stays in the settings.
fn whole(band: &Value) -> Value {
    let parts = BAND_KEYS.iter().map(|key| {
        let value = match (*key, &band[*key]) {
            ("first", Value::Bool(false)) => Value::Null,
            ("gain", Value::String(_)) => Value::Null,
            (_, Value::String(text)) if text.trim().is_empty() => Value::Null,
            (_, Value::Array(all)) if all.is_empty() => Value::Null,
            (_, value) => value.clone(),
        };
        (key.to_string(), value)
    });
    Value::Object(parts.collect())
}

impl Station {
    /// The receivers the station uses, with their names. The first one has the bands that name none.
    pub fn page_radios(&self) -> Vec<(String, String)> {
        let setup = self.told().map(|t| t.0["station"]["setup"].clone());
        let there = self.receivers_there(&setup.unwrap_or_default());
        let takes_all = self.manage.radios.iter().any(|r| r == "all");
        let in_use = |address: &String, is_there: bool| {
            self.manage.radios.contains(address)
                || takes_all && is_there && perfect_sdr_engine::usb::is_address(address)
        };
        let radios = there.into_iter().filter(|r| in_use(&r.0, r.2));
        let mut radios: Vec<_> = radios.map(|r| (r.0, r.1)).collect();
        // Bands can name one that the station does not have at the moment.
        for band in &self.manage.page.bands {
            let named = band["radio"].as_str().unwrap_or_default();
            if !named.is_empty() && radios.iter().all(|r| r.0 != named) {
                radios.push((named.into(), named.into()));
            }
        }
        radios
    }

    /// The radio a band belongs to, as one of `page_radios`. Empty if the station has said none.
    fn radio_of(&self, band: &Value) -> String {
        let named = band["radio"].as_str().unwrap_or_default();
        match named.is_empty() {
            true => self.page_radios().first().map(|r| r.0.clone()),
            false => Some(named.to_string()),
        }
        .unwrap_or_default()
    }

    /// Puts the chosen band into the fields.
    pub fn fill_band(&mut self) {
        let page = &mut self.manage.page;
        page.band = page.band.min(page.bands.len().saturating_sub(1));
        let band = page.bands.get(page.band).cloned().unwrap_or_default();
        for (name, key) in BAND_FIELDS {
            let text = match key {
                "times" => told_times(&band[key]),
                _ => number_words(&band[key]),
            };
            self.texts.insert(name, text);
        }
    }

    /// What the fields make of the chosen band.
    fn typed_band(&self, band: &mut Value) -> Result<(), String> {
        let word = |name| self.text(name).trim().to_string();
        let number = |name: &'static str| -> Result<Value, String> {
            let text = word(name).replace(',', ".");
            match (text.is_empty(), text.parse::<f64>()) {
                (true, _) => Ok(Value::Null),
                (_, Ok(number)) if number.is_finite() => Ok(json!(number)),
                _ => Err(format!("{name}: “{text}” is no number")),
            }
        };
        let above = |name: &'static str| -> Result<Value, String> {
            match number(name)? {
                Value::Null => Ok(Value::Null),
                number if number.as_f64().is_some_and(|n| n > 0.0) => Ok(number),
                _ => Err(format!("“{}” is no frequency", word(name))),
            }
        };
        band["name"] = json!(word(BAND_NAME));
        band["frequency"] = above(START)?;
        let (start, middle) = (band["frequency"].as_f64(), above(MIDDLE)?);
        band["width"] = above(BAND_WIDTH)?;
        // Whoever knows only where visitors begin gets the middle from us.
        band["center"] = match (start, middle.as_f64()) {
            (Some(start), middle) => {
                let fits = middle_for(start, middle, band["width"].as_f64());
                json!(fits.or(middle))
            }
            (None, Some(middle)) => json!(middle),
            (None, None) => return Err("The band needs the frequency where visitors begin".into()),
        };
        band["times"] = json!(typed_times(&word(BAND_TIMES)));
        band["gain"] = match word(BAND_GAIN).to_lowercase().as_str() {
            "" | "auto" => Value::Null,
            _ => number(BAND_GAIN)?,
        };
        band["correction_ppm"] = number(BAND_PPM)?;
        band["antenna"] = json!(word(BAND_ANTENNA));
        band["meter"] = number(BAND_METER)?;
        Ok(())
    }

    /// All bands for the station, the chosen one as the fields say it.
    pub fn typed_bands(&self) -> Result<Vec<Value>, String> {
        let page = &self.manage.page;
        let mut all = page.bands.clone();
        if let Some(band) = all.get_mut(page.band) {
            self.typed_band(band)?;
        }
        Ok(all.iter().map(whole).collect())
    }

    /// What the station would refuse, in words that say what to do.
    pub fn check_bands(&self, bands: &Value) -> Result<(), String> {
        let bands = bands.as_array().map(Vec::as_slice).unwrap_or_default();
        for (radio, name) in self.page_radios() {
            let own = bands.iter().filter(|b| self.radio_of(b) == radio);
            let (all, always) = own.fold((0, 0), |(all, always), band| {
                (all + 1, always + usize::from(band["times"].is_null()))
            });
            // Visitors choose between the bands that have no times.
            let chosen = !self.manage.page.choose.is_empty() && always >= 1;
            if all > 1 && always != 1 && !chosen {
                return Err(format!(
                    "{}: one of its bands has to be without times, the others need times",
                    raw(&name)
                ));
            }
        }
        Ok(())
    }

    /// The middle of a band has to be near the place where visitors begin.
    pub fn fit_middle(&mut self) {
        let mut band = json!({});
        if self.typed_band(&mut band).is_ok() {
            self.texts.insert(MIDDLE, number_words(&band["center"]));
        }
    }

    /// Keeps what the fields say in the chosen band. `false` with a word about it if they cannot be read.
    fn keep_band(&mut self) -> bool {
        let place = self.manage.page.band;
        let Some(mut band) = self.manage.page.bands.get(place).cloned() else {
            return true;
        };
        match self.typed_band(&mut band) {
            Ok(()) => {
                self.manage.page.bands[place] = band;
                true
            }
            Err(why) => {
                self.say(why);
                false
            }
        }
    }

    pub fn choose_page_band(&mut self, place: usize) {
        if self.manage.page.adds.is_none() && place == self.manage.page.band {
            return;
        }
        if self.keep_band() {
            self.manage.page.adds = None;
            self.manage.page.band = place;
            self.fill_band();
        }
    }

    pub fn remove_band(&mut self) {
        let page = &mut self.manage.page;
        if page.band < page.bands.len() {
            page.bands.remove(page.band);
        }
        self.fill_band();
    }

    /// Opens the card that adds bands.
    pub fn show_new_bands(&mut self) {
        self.show_page_part(crate::public_view::PagePart::Bands);
        if self.keep_band() {
            self.manage.page.adds = Some(Vec::new());
        }
    }

    /// Whether the page has a band at this place already.
    fn has_band(&self, offered: &Band) -> bool {
        let half = f64::from(offered.width) / 2.0;
        let is_it = |band: &Value| {
            let center = band["center"].as_f64();
            center.is_some_and(|c| (c - offered.center).abs() < half)
        };
        self.manage.page.bands.iter().any(is_it)
    }

    /// Chooses one of `BANDS` to be added, or takes it back. `BANDS.len()` is a band of the owner's own.
    pub fn toggle_new_band(&mut self, offered: usize) {
        let first = self.page_radios().first().map(|r| r.0.clone());
        let Some(adds) = &mut self.manage.page.adds else {
            return;
        };
        match adds.iter().position(|a| a.0 == offered) {
            Some(place) => {
                adds.remove(place);
            }
            None => adds.push((offered, first.unwrap_or_default())),
        }
    }

    /// Puts the chosen bands into the list. They count once the page is saved.
    pub fn add_bands(&mut self) {
        let Some(adds) = self.manage.page.adds.take() else {
            return;
        };
        if adds.is_empty() {
            return;
        }
        let first = self.page_radios().first().map(|r| r.0.clone());
        for (offered, radio) in adds {
            // The first receiver needs no name, and a station with one receiver keeps its settings short.
            let radio = Some(radio).filter(|r| Some(r) != first.as_ref() && !r.is_empty());
            let band = match BANDS.get(offered) {
                Some(band) => {
                    let open = &mut self.manage.page.open;
                    let is_open = open.iter().any(|w| w.starts_with(band.needs));
                    if !is_open {
                        open.push(band.needs.into());
                    }
                    json!({"name": band.name, "center": band.center, "width": band.width,
                        "frequency": band.start, "mode": band.mode, "radio": radio})
                }
                None => json!({"radio": radio}),
            };
            self.manage.page.bands.push(band);
        }
        self.manage.page.band = self.manage.page.bands.len() - 1;
        self.fill_band();
        self.say("Save, then the visitors have them");
    }

    /// What the chosen band is set to with a press.
    fn set_page_band(&mut self, key: &'static str, value: Value) {
        let page = &mut self.manage.page;
        if let Some(band) = page.bands.get_mut(page.band) {
            band[key] = value;
        }
    }

    fn band_line(&self, place: usize, told: &Value, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.manage.page;
        let band = &page.bands[place];
        let on = page.adds.is_none() && page.band == place;
        let start = band["frequency"].as_f64().or(band["center"].as_f64());
        let mode = band["mode"].as_str().unwrap_or_default();
        let begins = start.map(|khz| format!("Begins at {khz} kHz {mode}"));
        let name = band_name(band);
        let here = told["listeners"].as_array().into_iter().flatten();
        let here = here.filter(|l| l["band"].as_str() == Some(&name)).count();
        let state = match (told["bands"][place]["active"].as_bool(), here) {
            (Some(false), _) => Some(("Not now".to_string(), false)),
            (_, n) if n > 0 => Some((format!("{n} listen now"), true)),
            (Some(true), _) => Some(("Open now".to_string(), true)),
            _ => None,
        };
        let times = told_times(&band["times"]);
        row()
            .id(("public band", place))
            .w_full()
            .min_h(px(tap(56.0)))
            .px(px(14.0))
            .py(px(8.0))
            .gap(px(12.0))
            .rounded(px(8.0))
            .cursor_pointer()
            .bg(rgb(hue().button))
            .border_2()
            .border_color(rgb(if on { hue().text_strong } else { hue().button }))
            .child(
                bold(raw(band_name(band)))
                    .flex_none()
                    .w(px(either(64.0, 76.0)))
                    .text_size(px(normal() + 3.0))
                    .text_color(rgb(hue().text_strong)),
            )
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .children(band_ends(band).map(|ends| div().truncate().child(raw(ends))))
                    .children(begins.map(|b| dim(b).truncate().text_size(px(small()))))
                    .children(
                        (!times.is_empty())
                            .then(|| dim(raw(times)).truncate().text_size(px(small()))),
                    ),
            )
            .children(state.map(|(words, is_good)| mark(words, is_good)))
            .named(format!("{}, {}", t("Band"), raw(band_name(band))))
            .pressed(on)
            .on_click(Self::act(cx, move |s| s.choose_page_band(place)))
            .into_any_element()
    }

    /// The bands as cards on the front of the page: what each is, which radio gives it, and who listens.
    pub fn band_cards(&self, told: &Value, cx: &mut Context<Self>) -> Div {
        let page = &self.manage.page;
        let radios = self.page_radios();
        let colors = theme().radios;
        let card = |id: gpui::ElementId| {
            column()
                .id(id)
                .flex_1()
                .min_w(px(either(230.0, 250.0)))
                .max_w(px(either(1000.0, 380.0)))
                .p(px(either(12.0, 14.0)))
                .gap(px(6.0))
                .rounded(px(either(12.0, 10.0)))
                .bg(rgb(hue().panel))
        };
        let cards =
            (0..page.bands.len()).map(|place| {
                let band = &page.bands[place];
                let name = band_name(band);
                let address = self.radio_of(band);
                let at = radios.iter().position(|r| r.0 == address);
                let radio = at.map(|at| {
                    let place = crate::which_radio::place_of(&radios[at].0);
                    match place == radios[at].1 {
                        true => place,
                        false => format!("{}, {place}", radios[at].1),
                    }
                });
                let color = at.map_or(hue().text_faint, |at| colors[at % colors.len()]);
                let here = told["listeners"].as_array().into_iter().flatten();
                let here = here.filter(|l| l["band"].as_str() == Some(&name)).count();
                let state = match (told["bands"][place]["active"].as_bool(), here) {
                    (Some(false), _) => ("Not now".to_string(), false),
                    (_, 0) => ("Nobody listens now".to_string(), false),
                    (_, n) => (format!("{n} listen now"), true),
                };
                card(("band card", place).into())
                    .child(
                        row()
                            .w_full()
                            .gap(px(10.0))
                            .child(
                                row()
                                    .flex_none()
                                    .justify_center()
                                    .size(px(40.0))
                                    .rounded(px(9.0))
                                    .bg(rgb(hue().button))
                                    .child(icon("spec", 22.0, color)),
                            )
                            .child(
                                column()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        bold(raw(name.clone()))
                                            .truncate()
                                            .text_size(px(normal() + 4.0))
                                            .text_color(rgb(hue().text_strong)),
                                    )
                                    .children(band_ends(band).map(|ends| {
                                        dim(raw(ends)).truncate().text_size(px(small()))
                                    })),
                            ),
                    )
                    .children(radio.map(|radio| {
                        row()
                            .w_full()
                            .gap(px(8.0))
                            .child(square(color, 10.0).rounded(px(3.0)))
                            .child(div().flex_1().min_w_0().truncate().child(raw(radio)))
                    }))
                    .child(
                        row()
                            .w_full()
                            .gap(px(8.0))
                            .child(row().flex_1().min_w_0().child(mark(state.0, state.1)))
                            .child(
                                button(("change band", place), "Change", Lit::No)
                                    .flex_none()
                                    .named(format!("{}, {}", t("Change"), raw(name)))
                                    .on_click(Self::act(cx, move |s| {
                                        s.show_page_part(crate::public_view::PagePart::Bands);
                                        s.choose_page_band(place);
                                    })),
                            ),
                    )
            });
        let add = card("add band card".into())
            .justify_center()
            .items_center()
            .min_h(px(96.0))
            .cursor_pointer()
            .border_2()
            .border_color(rgb(hue().line))
            .bg(gpui::transparent_black())
            .child(icon("plus", 22.0, hue().text))
            .child(bold("Add a band"));
        let mut cards: Vec<_> = cards.collect();
        let add = add.on_click(Self::act(cx, Self::show_new_bands));
        cards.push(add);
        match phone() {
            true => column().flex_none().w_full().gap(px(10.0)).children(cards),
            false => row()
                .flex_none()
                .w_full()
                .flex_wrap()
                .items_stretch()
                .gap(px(10.0))
                .children(cards),
        }
    }

    /// The list of the bands, below the receiver that gives each.
    fn band_list(&self, told: &Value, cx: &mut Context<Self>) -> Div {
        let page = &self.manage.page;
        let add = button("add public band", "Add a band", MAIN)
            .on_click(Self::act(cx, Self::show_new_bands));
        let mut card = sheet(sheet_head("Bands", vec![add.into_any_element()]));
        let radios = self.page_radios();
        let colors = theme().radios;
        let mut shown = 0;
        for (i, (address, name)) in radios.iter().enumerate() {
            let own = (0..page.bands.len()).filter(|b| self.radio_of(&page.bands[*b]) == *address);
            let own: Vec<usize> = own.collect();
            if own.is_empty() {
                continue;
            }
            shown += own.len();
            let turns = (own.len() > 1).then(|| {
                note("This receiver has one band at a time. The band without times is there whenever no other one is")
            });
            card = card
                .child(
                    row()
                        .w_full()
                        .pt(px(4.0))
                        .gap(px(8.0))
                        .child(square(colors[i % colors.len()], 11.0))
                        .child(bold(raw(name)).flex_none())
                        .child(dim(raw(address)).flex_1().min_w_0().truncate()),
                )
                .children(own.into_iter().map(|place| self.band_line(place, told, cx)))
                .children(turns);
        }
        // Before the station has said which receivers it has.
        let others = (0..page.bands.len()).filter(|_| shown == 0);
        card = card.children(others.map(|place| self.band_line(place, told, cx)));
        if page.bands.is_empty() {
            card = card.child(note(
                "No band yet. Add one, that is enough for a page that works",
            ));
        }
        card.child(note(
            "Two bands at the same time need a receiver each. A receiver that is plugged in at the station appears below Receivers",
        ))
    }

    /// Everything the chosen band can be told.
    fn page_band_card(&self, cx: &mut Context<Self>) -> Div {
        let page = &self.manage.page;
        let Some(band) = page.bands.get(page.band) else {
            return self.new_bands_card(cx);
        };
        let remove = button("remove public band", "Remove", Lit::No)
            .text_color(rgb(hue().transmit_text))
            .named(format!("{}, {}", t("Remove"), raw(band_name(band))))
            .on_click(Self::act(cx, Self::remove_band));
        let title = raw(band_name(band));
        let mut card = sheet(sheet_head(title, vec![remove.into_any_element()]));
        let radios = self.page_radios();
        if radios.len() > 1 {
            let mine = self.radio_of(band);
            let first = radios[0].0.clone();
            let chips = radios.iter().enumerate().map(|(i, (address, name))| {
                let (address, first) = (address.clone(), first.clone());
                choice(("band radio", i), raw(name), mine == address)
                    .named(format!("{}, {}", t("Receiver"), raw(name)))
                    .on_click(Self::act(cx, move |s| {
                        let radio = Some(address.clone()).filter(|a| *a != first);
                        s.set_page_band("radio", json!(radio));
                    }))
            });
            let chips: Vec<_> = chips.collect();
            card = card.child(set_line(
                "Receiver",
                "",
                row().flex_wrap().justify_end().gap(px(6.0)).children(chips),
            ));
        }
        let field = |s: &Self, name: &'static str, hint: &'static str, cx: &mut Context<Self>| {
            boxed(190.0, s.field(name, hint, cx))
        };
        let mode = band["mode"].as_str().unwrap_or_default().to_string();
        let modes = std::iter::once("")
            .chain(MODES)
            .enumerate()
            .map(|(i, word)| {
                let label: SharedString = match word {
                    "" => "By itself".into(),
                    word => raw(word),
                };
                choice(("band mode", i), label, mode.eq_ignore_ascii_case(word))
                    .named(format!(
                        "{}, {}",
                        t("Mode"),
                        if word.is_empty() { "By itself" } else { word }
                    ))
                    .on_click(Self::act(cx, move |s| {
                        s.set_page_band("mode", json!(Some(word).filter(|w| !w.is_empty())));
                    }))
            });
        let modes: Vec<_> = modes.collect();
        let width = self.text(BAND_WIDTH).trim().to_string();
        let widths = WIDTHS.iter().enumerate().map(|(i, khz)| {
            let on = width == khz.to_string() || width.is_empty() && *khz == 960;
            choice(("band width", i), raw(khz.to_string()), on)
                .named(format!("{}, {khz} kHz", t("Width")))
                .on_click(Self::act(cx, move |s| {
                    s.texts.insert(BAND_WIDTH, khz.to_string());
                }))
        });
        let widths: Vec<_> = widths.collect();
        let is_first = band["first"] == true;
        let chips = |all: Vec<gpui::Stateful<Div>>| {
            row()
                .flex_shrink(1.0)
                .min_w_0()
                .flex_wrap()
                .justify_end()
                .gap(px(6.0))
                .children(all)
        };
        card.child(set_line(
            self.label("Name", BAND_NAME, cx),
            "",
            field(self, BAND_NAME, "Such as 40 m", cx),
        ))
        .child(set_line(
            self.label("Visitors begin at, in kHz", START, cx),
            "",
            field(self, START, "Such as 7090", cx),
        ))
        .child(set_line("Mode there", "", chips(modes)))
        .child(set_line(
            self.label("Middle in kHz", MIDDLE, cx),
            "A bit beside where people talk",
            field(self, MIDDLE, "Empty finds it by itself", cx),
        ))
        .child(set_line(
            self.label("Width in kHz", BAND_WIDTH, cx),
            "",
            chips(widths),
        ))
        .child(set_line(
            self.label("When it is there", BAND_TIMES, cx),
            "Empty is always, or whenever no other band of the receiver has its time",
            field(self, BAND_TIMES, "Such as 18:00-06:00", cx),
        ))
        .child(set_line(
            self.label("Gain in dB", BAND_GAIN, cx),
            "",
            field(self, BAND_GAIN, "By itself", cx),
        ))
        .child(set_line(
            self.label("Correction in ppm", BAND_PPM, cx),
            "",
            field(self, BAND_PPM, "0", cx),
        ))
        .child(set_line(
            self.label("Antenna of this band", BAND_ANTENNA, cx),
            "",
            field(self, BAND_ANTENNA, "As on the page", cx),
        ))
        .child(set_line(
            self.label("Add for dBm and S", BAND_METER, cx),
            "",
            field(self, BAND_METER, "Not measured", cx),
        ))
        .child(set_line(
            "The page opens with this band",
            "",
            switch("band first", "The page opens with this band", is_first).on_click(Self::act(
                cx,
                move |s| {
                    let page = &mut s.manage.page;
                    let chosen = page.band;
                    for (i, band) in page.bands.iter_mut().enumerate() {
                        band["first"] = json!(i == chosen && !is_first);
                    }
                },
            )),
        ))
    }

    /// The bands that are added with a press, and the receiver for each.
    fn new_bands_card(&self, cx: &mut Context<Self>) -> Div {
        let adds = self.manage.page.adds.clone().unwrap_or_default();
        let radios = self.page_radios();
        let tile = |i: usize, name: SharedString, about: SharedString, has: bool, on: bool| {
            let text = if on { hue().selected_text } else { hue().text };
            column()
                .id(("new band", i))
                .flex_1()
                .min_w(px(either(96.0, 118.0)))
                .px(px(12.0))
                .py(px(9.0))
                .gap(px(2.0))
                .rounded(px(8.0))
                .cursor_pointer()
                .bg(rgb(if on { hue().selected } else { hue().button }))
                .text_color(rgb(text))
                .when(has, |d| d.opacity(0.45))
                .child(bold(name.clone()).text_size(px(normal() + 1.0)))
                .child(div().text_size(px(small())).child(about))
                .named(name)
                .pressed(on)
        };
        let is_chosen = |i: usize| adds.iter().any(|a| a.0 == i);
        let mut tiles = Vec::new();
        for (i, band) in BANDS.iter().enumerate() {
            let has = self.has_band(band);
            let half = f64::from(band.width) / 2.0;
            let about: SharedString = match has {
                true => "Is there".into(),
                false => raw(format!(
                    "{:.2} – {:.2} MHz",
                    (band.center - half) / 1e3,
                    (band.center + half) / 1e3
                )),
            };
            let name: SharedString = match band.name {
                "FM radio" => "FM radio".into(),
                name => raw(name),
            };
            let one = tile(i, name, about, has, is_chosen(i));
            tiles.push(match has {
                true => one,
                false => one.on_click(Self::act(cx, move |s| s.toggle_new_band(i))),
            });
        }
        let own = BANDS.len();
        tiles.push(
            tile(
                own,
                "Another one".into(),
                "You type the frequency".into(),
                false,
                is_chosen(own),
            )
            .on_click(Self::act(cx, move |s| s.toggle_new_band(own))),
        );
        let mut card = sheet(sheet_head(
            "Add a band",
            vec![dim("Choose as many as you like").into_any_element()],
        ))
        .child(row().w_full().flex_wrap().gap(px(8.0)).children(tiles));
        if radios.len() > 1 && !adds.is_empty() {
            card = card.child(bold("Which receiver gives it?").pt(px(6.0)));
            for (place, (offered, mine)) in adds.iter().enumerate() {
                let name: SharedString = match BANDS.get(*offered) {
                    Some(band) => raw(band.name),
                    None => "Another one".into(),
                };
                let chips = radios.iter().enumerate().map(|(i, (address, radio))| {
                    let address = address.clone();
                    choice(
                        ("new band radio", place * 100 + i),
                        raw(radio),
                        *mine == address,
                    )
                    .named(format!("{name}, {}", raw(radio)))
                    .on_click(Self::act(cx, move |s| {
                        let adds = s.manage.page.adds.as_mut();
                        if let Some(add) = adds.and_then(|a| a.get_mut(place)) {
                            add.1 = address.clone();
                        }
                    }))
                });
                let chips: Vec<_> = chips.collect();
                card = card.child(set_line(
                    name.clone(),
                    "",
                    row().flex_wrap().justify_end().gap(px(6.0)).children(chips),
                ));
            }
        }
        let count = adds.len();
        let label = match count {
            0 => "Add".to_string(),
            1 => "Add 1 band".to_string(),
            n => format!("Add {n} bands"),
        };
        card.child(note(
            "Bands of the same receiver take turns. What a band needs open to visitors is switched on with it",
        ))
        .child(
            row()
                .w_full()
                .justify_end()
                .gap(px(8.0))
                .child(
                    button("cancel new bands", "Cancel", Lit::No).on_click(Self::act(cx, |s| {
                        s.manage.page.adds = None;
                    })),
                )
                .child(
                    button("add new bands", label, MAIN)
                        .when(count == 0, |b| b.opacity(0.4))
                        .on_click(Self::act(cx, Self::add_bands)),
                ),
        )
    }

    /// Who changes the band, for stations where a receiver has several.
    fn page_chooses_card(&self, cx: &mut Context<Self>) -> Option<Div> {
        let page = &self.manage.page;
        let radios = self.page_radios();
        let shares = radios.iter().any(|(radio, _)| {
            let own = page
                .bands
                .iter()
                .filter(|band| self.radio_of(band) == *radio);
            own.count() > 1
        });
        if !shares && page.choose.is_empty() {
            return None;
        }
        let rules = CHOOSES.iter().enumerate().map(|(i, (word, label, about))| {
            let on = page.choose == *word;
            set_line(
                *label,
                about,
                switch(("page chooses", i), *label, on).on_click(Self::act(cx, move |s| {
                    s.manage.page.choose = (*word).into();
                })),
            )
        });
        let rules: Vec<_> = rules.collect();
        let card = sheet(self.label(CHOOSE, CHOOSE, cx)).children(rules).child(note(
            "A band that visitors chose stays at least five minutes. When nobody listens any more, the clock has the receiver again",
        ));
        Some(card)
    }

    /// The part Bands of the page.
    pub fn bands_part(&self, told: &Value, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let right = match self.manage.page.adds {
            Some(_) => self.new_bands_card(cx),
            None => self.page_band_card(cx),
        };
        // The settings of a band need their width, the list takes the rest.
        let right = match phone() {
            true => right,
            false => right.flex_none().w(px(376.0)),
        };
        let left = column()
            .flex_1()
            .min_w(px(either(240.0, 340.0)))
            .gap(px(10.0))
            .child(self.band_list(told, cx).flex_none().w_full())
            .children(
                self.page_chooses_card(cx)
                    .map(|card| card.flex_none().w_full()),
            );
        vec![beside_each_other(vec![left, right]).into_any_element()]
    }

    /// What the list of the parts says about the bands.
    pub fn bands_words(&self) -> String {
        let names = self.manage.page.bands.iter().map(band_name);
        names.collect::<Vec<_>>().join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_band_is_told_whole() {
        let band = json!({"name": "2 m", "center": 145005, "first": false, "gain": "auto", "times": [], "antenna": " "});
        let told = whole(&band);
        assert_eq!(told.as_object().unwrap().len(), BAND_KEYS.len());
        assert_eq!(told["name"], "2 m");
        for gone in ["first", "gain", "times", "antenna", "radio", "meter"] {
            assert!(told[gone].is_null(), "{gone}");
        }
        assert_eq!(band_name(&band), "2 m");
        assert_eq!(band_name(&json!({"center": 7100})), "7.1 MHz");
        assert_eq!(
            band_ends(&json!({"center": 145000, "width": 2400})).unwrap(),
            "143.8 – 146.2 MHz"
        );
        assert_eq!(band_ends(&json!({})), None);
    }
}
