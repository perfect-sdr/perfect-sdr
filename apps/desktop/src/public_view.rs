// SPDX-License-Identifier: MPL-2.0

//! How the public page of a station is shown to its owner: first whether it is on, who reaches it and what is wrong, then
//! one line for each thing that can be set, with what it is now. A line opens when it is pressed. What stands in the lines
//! is in `public_page.rs`.

use gpui::{AnyElement, Context, Div, Stateful, div, px, rgb};
use serde_json::Value;

use crate::manage::Part;
use crate::phone::kit::two_lines;
use crate::public_page::*;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::{raw, t};

/// What can be opened, from the top to the bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    Now,
    Band,
    About,
    Address,
    Offers,
    Events,
    MoveIn,
}

impl Fold {
    pub const ALL: [Fold; 7] = [
        Fold::Now,
        Fold::Band,
        Fold::About,
        Fold::Address,
        Fold::Offers,
        Fold::Events,
        Fold::MoveIn,
    ];

    fn title(self) -> &'static str {
        match self {
            Fold::Now => "Listeners and messages",
            Fold::Band => "What can be heard",
            Fold::About => "About the station",
            Fold::Address => "Address on the internet",
            Fold::Offers => OFFERS,
            Fold::Events => EVENTS,
            Fold::MoveIn => MOVE_IN,
        }
    }

    /// Whether its fields count only after the station has started again.
    fn is_saved(self) -> bool {
        !matches!(self, Fold::Now | Fold::MoveIn)
    }
}

/// What the owner should look at, in words that are translated.
fn problems(told: &Value) -> Vec<String> {
    let mut all = Vec::new();
    let domain = &told["domain"];
    for problem in [&domain["problem"], &domain["certificate"]["problem"]] {
        all.extend(problem.as_str().map(|p| t(p).to_string()));
    }
    let band = &told["settings"]["band"][0];
    let number = |key: &str| band[key].as_f64();
    if let (Some(center), Some(start)) = (number("center"), number("frequency")) {
        let width = number("width").unwrap_or(960.0);
        if (center - start).abs() > width / 2.0 {
            let why = "Visitors begin outside of the band and hear nothing. Open What can be heard, and save it again";
            all.push(t(why).to_string());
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

/// A band of the settings as one reads it.
fn band_words(settings: &Value) -> Option<String> {
    let band = &settings["band"][0];
    let start = band["frequency"].as_f64().or(band["center"].as_f64())?;
    let name = band["name"].as_str().filter(|n| !n.is_empty());
    let mode = band["mode"].as_str().unwrap_or_default();
    let place = format!("{start} kHz {mode}");
    let more = settings["band"].as_array().map_or(0, Vec::len);
    let more = (more > 1).then(|| format!("+{}", more - 1));
    let parts = [name.map(String::from), Some(place.trim().into()), more];
    Some(parts.into_iter().flatten().collect::<Vec<_>>().join(" · "))
}

fn joined(parts: impl IntoIterator<Item = String>) -> String {
    let parts = parts.into_iter().filter(|p| !p.is_empty());
    parts.collect::<Vec<_>>().join(" · ")
}

impl Station {
    /// Opens one part of the public page, from the search.
    pub fn show_page_part(&mut self, fold: Fold) {
        self.show_station_part(Part::Public);
        self.manage.page.fold = Some(fold);
    }

    /// Switches the page on or off at once. The station starts again for it.
    fn switch_page(&mut self) {
        self.manage.page.on = !self.manage.page.on;
        if self.manage.page.on
            && self.text(START).trim().is_empty()
            && self.text(MIDDLE).trim().is_empty()
        {
            self.manage.page.on = false;
            self.manage.page.fold = Some(Fold::Band);
            return self.say("Choose first what visitors hear");
        }
        self.save_page();
    }

    /// The whole part of the page. Nothing for a station that cannot have one.
    pub fn page_lines(&self, told: &Value, moving: &Value, cx: &mut Context<Self>) -> Option<Div> {
        if !told.is_object() {
            return None;
        }
        let is_on = told["on"] == true;
        let has_settings = told["settings"].is_object();
        let folds = Fold::ALL.into_iter().filter(|fold| match fold {
            Fold::Now => is_on,
            _ => has_settings,
        });
        let folds: Vec<_> = folds
            .map(|fold| self.page_fold(fold, told, moving, cx))
            .collect();
        Some(
            column()
                .w_full()
                .gap(px(10.0))
                .child(self.label(PAGE, PAGE, cx))
                .child(self.page_state(told, cx))
                .children(folds),
        )
    }

    /// Where the page is: for everybody, and in the own network.
    pub fn page_places(&self, told: &Value) -> (Option<String>, Option<String>) {
        if told["on"] != true {
            return (None, None);
        }
        let far = told["domain"]["link"].as_str().map(String::from);
        (far, self.page_link(told))
    }

    /// Whether it is on, what is wrong, and the numbers of now.
    fn page_state(&self, told: &Value, cx: &mut Context<Self>) -> Div {
        let is_on = told["on"] == true;
        let (far, near) = self.page_places(told);
        let (title, about) = match (is_on, &far) {
            (false, _) => (
                "The page is off",
                "When it is on, everybody can listen in a browser, without a password and without this app",
            ),
            (true, Some(_)) => ("The page is on", "Everybody on the internet can listen"),
            (true, None) => (
                "The page is on",
                "Only who is in your own network can listen. For everybody, open Address on the internet",
            ),
        };
        let link = far.clone().or(near.clone());
        let has_settings = told["settings"].is_object();
        let head = row()
            .w_full()
            .gap(px(12.0))
            .child(
                square(
                    if is_on {
                        theme().radios[0]
                    } else {
                        hue().text_faint
                    },
                    12.0,
                )
                .rounded(px(6.0)),
            )
            .child(two_lines(title, about))
            .children(has_settings.then(|| {
                let label = if is_on { "Switch off" } else { "Switch on" };
                button(
                    "public page",
                    label,
                    if is_on { Lit::No } else { MAIN.into() },
                )
                .flex_none()
                .when(is_on, |b| b.bg(rgb(hue().panel)))
                .named(format!("{label}, {PAGE}"))
                .on_click(Self::act(cx, Self::switch_page))
            }));
        let place = |name: &'static str, link: String| {
            row()
                .w_full()
                .gap(px(10.0))
                .text_size(px(small()))
                .child(dim(name).flex_none().w(px(110.0)))
                .child(div().flex_1().min_w_0().child(raw(link)))
        };
        let deeds = link.map(|link| {
            let (opened, copied, widgets) = (link.clone(), link.clone(), format!("{link}widgets"));
            row()
                .w_full()
                .flex_wrap()
                .gap(px(8.0))
                .child(
                    button("open public page", "Show the page", MAIN)
                        .flex_none()
                        .on_click(Self::act(cx, move |s| s.shared.open = Some(opened.clone()))),
                )
                .child(
                    button("copy public page", "Copy address", Lit::No)
                        .flex_none()
                        .bg(rgb(hue().panel))
                        .on_click(Self::act(cx, move |s| {
                            s.copy = Some(copied.clone());
                            s.say("The address is copied");
                        })),
                )
                .child(
                    button("open widgets", "Widgets", Lit::No)
                        .flex_none()
                        .bg(rgb(hue().panel))
                        .on_click(Self::act(cx, move |s| {
                            s.shared.open = Some(widgets.clone());
                        })),
                )
        });
        let problems = if is_on { problems(told) } else { Vec::new() };
        let problems = problems.into_iter().map(|problem| {
            row()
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
        });
        column()
            .w_full()
            .p(px(12.0))
            .gap(px(12.0))
            .rounded(px(10.0))
            .bg(rgb(hue().button))
            .child(head)
            .children(problems)
            .children(far.map(|far| place("Internet", far)))
            .children(near.map(|near| place("Own network", near)))
            .children(is_on.then(|| Self::page_numbers(told)))
            .children(deeds)
    }

    fn page_numbers(told: &Value) -> Div {
        let count = |name: &str| told[name].as_array().map_or(0, Vec::len);
        let today = &told["days"][0];
        let number = |key: &str| today[key].as_f64().unwrap_or(0.0);
        let listeners = match told["places"].as_u64() {
            Some(places) => format!("{} / {places}", count("listeners")),
            None => count("listeners").to_string(),
        };
        let all = [
            ("Listeners now", listeners),
            ("Visits today", number("visits").to_string()),
            ("Heard today", hours(number("heard"))),
            ("Messages", count("letters").to_string()),
        ];
        let all = all.into_iter().map(|(name, value)| {
            column()
                .flex_1()
                .min_w(px(either(140.0, 96.0)))
                .px(px(10.0))
                .py(px(8.0))
                .gap(px(2.0))
                .rounded(px(8.0))
                .bg(rgb(hue().panel))
                .child(bold(raw(value)).text_size(px(normal() + 4.0)))
                .child(dim(name).text_size(px(small())))
        });
        row().w_full().flex_wrap().gap(px(8.0)).children(all)
    }

    /// What a line says while it is closed, already translated.
    fn fold_words(&self, fold: Fold, told: &Value, moving: &Value) -> String {
        let settings = &told["settings"];
        let word = |key: &str| settings[key].as_str().unwrap_or_default().to_string();
        let count = |name: &str| told[name].as_array().map_or(0, Vec::len);
        let page = &self.manage.page;
        match fold {
            Fold::Now => {
                let blocked = count("blocked");
                let letters = count("letters");
                joined([
                    match count("listeners") {
                        0 => t("Nobody listens now").to_string(),
                        n => t(&format!("{n} listen now")).to_string(),
                    },
                    match letters {
                        0 => String::new(),
                        n => t(&format!("{n} messages")).to_string(),
                    },
                    match blocked {
                        0 => String::new(),
                        n => t(&format!("{n} blocked")).to_string(),
                    },
                ])
            }
            Fold::Band => band_words(settings)
                .unwrap_or_else(|| t("Choose a band, that is enough to begin").to_string()),
            Fold::About => {
                match joined(["callsign", "locator", "antenna", "radio", "computer"].map(word)) {
                    empty if empty.is_empty() => {
                        t("Say who you are and what antenna you have").to_string()
                    }
                    words => words,
                }
            }
            Fold::Address => match settings["domain"]["name"].as_str() {
                Some(name) if !name.is_empty() => name.to_string(),
                _ => t("None, only your own network reaches the page").to_string(),
            },
            Fold::Offers => {
                let on = OFFERED.iter().zip(page.offers).filter(|o| o.1);
                match joined(on.map(|o| t(o.0.0).to_string())) {
                    empty if empty.is_empty() => t("Only sound and waterfall").to_string(),
                    words => words,
                }
            }
            Fold::Events => {
                let events = page.events.iter().flatten();
                let names = events.filter_map(|e| e["name"].as_str().map(String::from));
                match joined(names) {
                    empty if empty.is_empty() => t("Nothing is announced").to_string(),
                    words => words,
                }
            }
            Fold::MoveIn => match moving["program"].as_str() {
                Some(program) => t(&format!("{program} was found")).to_string(),
                None => t("Takes over its bands, names and logo").to_string(),
            },
        }
    }

    fn page_fold(
        &self,
        fold: Fold,
        told: &Value,
        moving: &Value,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let is_open = self.manage.page.fold == Some(fold);
        let title = fold.title();
        let head = row()
            .id(("page fold", fold as usize))
            .w_full()
            .min_h(px(tap(52.0)))
            .px(px(12.0))
            .gap(px(12.0))
            .cursor_pointer()
            .child(two_lines(title, raw(self.fold_words(fold, told, moving))))
            .child(icon(
                if is_open { "down" } else { "after" },
                14.0,
                hue().text_dim,
            ))
            .named(title)
            .pressed(is_open)
            .on_click(Self::act(cx, move |s| {
                s.editing = None;
                s.manage.page.fold = (!is_open).then_some(fold);
            }));
        let inside = is_open.then(|| {
            let save = fold.is_saved().then(|| {
                row()
                    .w_full()
                    .flex_wrap()
                    .gap(px(10.0))
                    .child(
                        button("save public page", "Save and restart", MAIN)
                            .flex_none()
                            .named("Save the public page and restart")
                            .on_click(Self::act(cx, Self::save_page)),
                    )
                    .child(
                        dim("What you change counts after that")
                            .flex_1()
                            .min_w(px(160.0))
                            .text_size(px(small())),
                    )
            });
            column()
                .w_full()
                .px(px(12.0))
                .pb(px(12.0))
                .gap(px(10.0))
                .child(self.fold_inside(fold, told, moving, cx))
                .children(save)
        });
        column()
            .id(("page part", fold as usize))
            .w_full()
            .rounded(px(10.0))
            .border_1()
            .border_color(rgb(hue().button))
            // The buttons inside have the color of a closed line.
            .when(!is_open, |d| d.bg(rgb(hue().button)))
            .child(head)
            .children(inside)
    }

    fn fold_inside(
        &self,
        fold: Fold,
        told: &Value,
        moving: &Value,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let line = || row().w_full().flex_wrap().items_start().gap(px(8.0));
        let inside = match fold {
            Fold::Now => column()
                .w_full()
                .gap(px(10.0))
                .child(self.notice_line(told, cx))
                .child(Self::page_use(told, cx)),
            Fold::Band => self.page_band_lines(cx),
            Fold::About => {
                let fields = FIELDS.iter().filter(|f| f.0 != PLACES);
                let fields: Vec<Div> = fields
                    .map(|(name, label, _, hint)| self.page_field(name, label, hint, cx))
                    .collect();
                line().children(fields)
            }
            Fold::Address => self.domain_lines(told, cx),
            Fold::Offers => self.offer_lines(cx),
            Fold::Events => {
                let (far, near) = self.page_places(told);
                self.event_lines(far.or(near).as_deref(), cx)
            }
            Fold::MoveIn => self.move_in_lines(moving, cx),
        };
        inside.into_any_element()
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
        assert_eq!(
            band_words(&good["settings"]).unwrap(),
            "70 cm · 433500 kHz NFM"
        );
        // As a station up to 0.76.0 kept it.
        let mut bad = good.clone();
        bad["settings"]["band"][0]["center"] = json!(1);
        bad["settings"]["open"] = json!([]);
        bad["listeners"] = json!([{}, {}]);
        bad["places"] = json!(2);
        bad["domain"] = json!({"problem": "No answer", "certificate": null});
        assert_eq!(problems(&bad).len(), 4);
        assert!(problems(&json!({"on": true})).is_empty());
        assert_eq!(band_words(&json!({})), None);
    }
}
