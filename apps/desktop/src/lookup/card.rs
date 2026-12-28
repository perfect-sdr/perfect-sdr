// SPDX-License-Identifier: MPL-2.0

//! What the card of somebody shows, for all sizes of screens. The frames around it are in `tablet/person_card.rs` and
//! `phone/person.rs`.

use gpui::{AnyElement, Context, Div, ImageSource, SharedString, Stateful, div, img, px, rgb};
use perfect_sdr_entity::{Class, Kind, Marks, Person, Status, Thing, Way};

use super::ask::Source;
use super::picture::Picture;
use super::{Facts, PAGE};
use crate::awards::bands;
use crate::phone::log::joined;
use crate::station::Station;
use crate::theme::*;
use crate::units;
use crate::words::prelude::*;
use crate::words::{raw, t};

/// Bands that stand in the tables also if nobody was worked there.
const USUAL: [&str; 10] = [
    "160 m", "80 m", "40 m", "30 m", "20 m", "17 m", "15 m", "12 m", "10 m", "6 m",
];
/// Letters of what somebody writes about themselves, until more is wanted.
const BEGINNING: usize = 420;
/// Earlier contacts on the card. The logbook has all.
const EARLIER: usize = 12;
/// Space between things of one group and between groups.
const GAP: f32 = 8.0;

/// A line of facts: its name, what it says, and what a click on it opens.
type Fact = (&'static str, SharedString, Option<String>);

/// Where a band and a mode are ticked.
type Places = Vec<(&'static str, Class, Status)>;

fn title(text: &'static str) -> Div {
    dim(text).flex_none().text_size(px(small()))
}

fn group(content: impl IntoIterator<Item = AnyElement>) -> Div {
    column()
        .flex_none()
        .w_full()
        .min_w_0()
        .gap(px(GAP - 2.0))
        .children(content)
}

fn wrap(buttons: impl IntoIterator<Item = Stateful<Div>>) -> Div {
    let buttons = buttons.into_iter().map(Stateful::flex_none);
    row().flex_wrap().gap(px(GAP - 2.0)).children(buttons)
}

/// Full if it is confirmed, a frame if it was only worked, and a dot if it would be new.
fn mark(status: Status, size: f32) -> Div {
    let mark = div().size(px(size)).rounded(px(3.0)).border_1();
    match status {
        Status::New => div()
            .size(px(4.0))
            .rounded(px(2.0))
            .bg(rgb(hue().text_faint)),
        Status::Worked => mark.border_color(rgb(hue().selected)),
        Status::Confirmed => mark
            .border_color(rgb(hue().selected))
            .bg(rgb(hue().selected)),
    }
}

/// What a contact would bring for one thing, and whether that is something new. Without a receiver nobody knows the band.
fn worth(marks: Marks, tuned: bool) -> (&'static str, bool) {
    match marks {
        m if m.ever == Status::New => ("New", true),
        m if tuned && m.band == Status::New => ("New on this band", true),
        m if tuned && m.mode == Status::New => ("New in this mode", true),
        m if m.ever == Status::Worked => ("Not confirmed", false),
        _ => ("Confirmed", false),
    }
}

/// The first address of a page in a text.
fn link_in(text: &str) -> Option<String> {
    let start = text.find("https://").or_else(|| text.find("http://"))?;
    let link = text[start..].split_whitespace().next()?;
    Some(link.trim_end_matches([',', '.', ')', ';']).into())
}

/// The address of a page as people write it, such as www.example.com.
fn page(text: &str) -> Option<String> {
    let text = text.trim();
    let plain = text.contains('.') && !text.contains(char::is_whitespace);
    link_in(text).or_else(|| (plain && !text.contains(':')).then(|| format!("https://{text}")))
}

/// Degrees with letters, such as 50.2708 N, 8.5417 E.
fn place_words((lat, lon): (f64, f64)) -> String {
    let north = if lat < 0.0 { "S" } else { "N" };
    let east = if lon < 0.0 { "W" } else { "E" };
    format!("{:.4} {north}, {:.4} {east}", lat.abs(), lon.abs())
}

/// The day of a date such as 20261224.
fn day_words(day: u32) -> String {
    format!("{}-{:02}-{:02}", day / 10_000, day / 100 % 100, day % 100)
}

impl Station {
    /// Everything about a callsign, in groups, for a card that is so wide inside.
    pub fn person_blocks(&self, call: &str, width: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let facts = self.facts_of(call);
        let mut all = vec![
            self.person_head(&facts).into_any_element(),
            self.person_buttons(&facts, cx).into_any_element(),
        ];
        if facts.person.is_none() && !facts.words.is_empty() {
            all.push(self.no_answer(&facts, cx).into_any_element());
        }
        all.extend(self.person_and_address(&facts, width, cx));
        all.push(self.worth_tiles(&facts, width).into_any_element());
        let places = self.worked_places(Kind::Call, &facts.call);
        if !places.is_empty() {
            all.push(band_table("This callsign", &places, width).into_any_element());
        }
        if let Some(dxcc) = facts.dxcc {
            let places = self.worked_places(Kind::Entity, &dxcc.to_string());
            all.push(band_table("This country", &places, width).into_any_element());
        }
        let groups = self.fact_groups(&facts);
        let columns = if width >= 560.0 { 2 } else { 1 };
        let each = (width - (columns - 1) as f32 * 24.0) / columns as f32;
        let groups: Vec<_> = groups
            .into_iter()
            .map(|(name, facts)| Self::fact_group(name, facts, cx).w(px(each)))
            .collect();
        all.push(
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .items_start()
                .gap_x(px(24.0))
                .gap_y(px(14.0))
                .children(groups)
                .into_any_element(),
        );
        all.extend(self.person_about(&facts, cx));
        all.push(self.earlier_contacts(&facts, cx).into_any_element());
        all.extend(self.person_sources(&facts));
        all
    }

    /// Callsign, name and place, and what is most important about a contact.
    fn person_head(&self, facts: &Facts) -> Div {
        let person = facts.person.as_deref();
        let name = person.map_or(SharedString::default(), |p| raw(&p.name));
        let city = person.map_or(SharedString::default(), |p| raw(&p.city));
        let country = match facts.country.as_str() {
            "" => t("No country in the list has it").to_string(),
            country => t(country.to_string()).to_string(),
        };
        let place = joined([city.to_string(), country]);
        let worth = self.worth_words(&facts.standing);
        let silent = person.is_some_and(|p| p.silent);
        column()
            .flex_none()
            .gap(px(3.0))
            .child(
                row()
                    .flex_wrap()
                    .gap_x(px(10.0))
                    .child(
                        bold(raw(&facts.call))
                            .text_size(px(normal() + 7.0))
                            .text_color(rgb(hue().text_strong)),
                    )
                    .child(div().min_w_0().text_size(px(normal() + 2.0)).child(name)),
            )
            .child(div().text_color(rgb(hue().text_soft)).child(place))
            .children(silent.then(|| bold("Silent key: this station is not on the air any more.")))
            .children((!worth.is_empty()).then(|| {
                row().pt(px(4.0)).child(
                    bold(worth)
                        .flex_none()
                        .px(px(9.0))
                        .py(px(3.0))
                        .rounded(px(theme().radius))
                        .bg(rgb(hue().selected))
                        .text_color(rgb(hue().selected_text)),
                )
            }))
    }

    /// First what one does with the station, then where else one can read about it.
    fn person_buttons(&self, facts: &Facts, cx: &mut Context<Self>) -> Div {
        let mut first = vec![
            button("log looked up", "Log contact", MAIN).on_click(Self::act(cx, |s| {
                s.close_person_sheet();
                s.log_looked_up();
            })),
            button("spot looked up", "Spot", false).on_click(Self::act(cx, |s| {
                s.close_person_sheet();
                s.spot_looked_up();
            })),
        ];
        if let Some(way) = facts.way {
            let ways = [
                ("Turn antenna", way.bearing, false),
                ("Long way", way.long().bearing, true),
            ];
            first.extend(ways.into_iter().filter_map(|(label, bearing, long)| {
                self.turn_the_way_button(label, &facts.call, bearing, long, cx)
            }));
        }
        if let Some(place) = facts.place {
            first.push(button("map of looked up", "Map", false).on_click(Self::act(
                cx,
                move |s| {
                    s.close_person_sheet();
                    s.show_place(place);
                },
            )));
            first.push(
                button("earth of looked up", "Google Earth", false)
                    .on_click(Self::act(cx, Self::looked_up_in_earth)),
            );
        }
        let person = facts.person.as_deref();
        if person.is_some_and(|p| !p.mail.is_empty()) {
            first.push(
                button("copy address", "Copy address", false)
                    .on_click(Self::act(cx, Self::copy_person_address)),
            );
        }
        first.push(
            button("look up again", "Look up again", false)
                .on_click(Self::act(cx, Self::look_up_again)),
        );
        let pages = self.pages_of(&facts.call).into_iter().enumerate();
        let pages = pages.map(|(i, (name, _))| {
            button(("page of person", i), name, false)
                .named(format!("Open page, {name}"))
                .on_click(Self::act(cx, move |s| s.open_page_of(i)))
        });
        let pages: Vec<_> = pages.collect();
        group([
            wrap(first).into_any_element(),
            row()
                .items_center()
                .gap(px(GAP))
                .child(title("Open page"))
                .child(wrap(pages).flex_1().min_w_0())
                .into_any_element(),
        ])
    }

    fn no_answer(&self, facts: &Facts, cx: &mut Context<Self>) -> Div {
        row()
            .flex_none()
            .flex_wrap()
            .gap(px(GAP))
            .child(dim(facts.words.clone()).min_w_0())
            .children((!self.is_asking(&facts.call)).then(|| {
                button("callbook settings", "Callbook settings", false)
                    .flex_none()
                    .on_click(Self::act(cx, |s| {
                        s.close_person_sheet();
                        s.open_settings(PAGE);
                    }))
            }))
    }

    /// The picture, and beside it where letters go and how else to reach the person.
    fn person_and_address(
        &self,
        facts: &Facts,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let person = facts.person.as_deref()?;
        let beside = width >= 460.0;
        let picture = self.person_picture(person, if beside { width * 0.42 } else { width }, cx);
        let lines = person.mail.lines();
        let lines: Vec<_> = lines.iter().map(|l| div().child(raw(l))).collect();
        let mut facts: Vec<Fact> = Vec::new();
        if !person.email.is_empty() {
            let link = format!("mailto:{}", person.email.trim());
            facts.push(("E-mail", raw(&person.email), Some(link)));
        }
        if !person.web.is_empty() {
            facts.push(("Web page", raw(&person.web), page(&person.web)));
        }
        if lines.is_empty() && facts.is_empty() && picture.is_none() {
            return None;
        }
        let address = (!lines.is_empty()).then(|| {
            let address = column().child(title("Address")).children(lines);
            address.into_any_element()
        });
        let reach = (!facts.is_empty()).then(|| Self::fact_lines(facts, cx).into_any_element());
        let words = group(address.into_iter().chain(reach));
        Some(
            div()
                .flex()
                .flex_none()
                .gap(px(14.0))
                .map(|d| match beside {
                    true => d.items_start(),
                    false => d.flex_col(),
                })
                .children(picture)
                .child(words.flex_1())
                .into_any_element(),
        )
    }

    fn person_picture(
        &self,
        person: &Person,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if person.picture.is_empty() {
            return None;
        }
        let load = |label: &'static str, cx: &mut Context<Self>| {
            button("picture of person", label, false)
                .flex_none()
                .on_click(Self::act(cx, Self::load_station_picture))
                .into_any_element()
        };
        Some(match self.station_picture(&person.picture) {
            None => load("Show the picture", cx),
            Some(Picture::Loading(_)) => dim("Loading the picture").flex_none().into_any_element(),
            Some(Picture::Failed) => load("Load the picture again", cx),
            Some(Picture::Here(image, wide)) => {
                // A small one is not blown up, and a tall one does not push everything else away.
                let own = image.size(0).width.0 as f32;
                let wide_as = width.min(own).min(300.0 * wide);
                img(ImageSource::Render(image.clone()))
                    .flex_none()
                    .w(px(wide_as))
                    .h(px(wide_as / wide))
                    .rounded(px(theme().radius))
                    .into_any_element()
            }
        })
    }

    /// Everything that counts for an award, and what a contact would bring for it.
    fn worth_tiles(&self, facts: &Facts, width: f32) -> Div {
        let tuned = self.receiver().is_some();
        let person = facts.person.as_deref().filter(|p| p.call == facts.call);
        let of = |what: fn(&Person) -> &String| person.map_or("", |p| what(p).as_str());
        let zone = |n: Option<u8>| n.map_or(String::new(), |n| n.to_string());
        let tiles = facts.standings.known().filter_map(|(thing, marks)| {
            let text = match thing {
                Thing::Country => facts.prefix.clone(),
                Thing::CqZone => zone(facts.cq),
                Thing::ItuZone => zone(facts.itu),
                Thing::Continent => facts.continent.clone(),
                Thing::Prefix => facts.standings.prefix.clone(),
                Thing::Grid => of(|p| &p.grid).into(),
                Thing::State => of(|p| &p.state).into(),
                Thing::County => of(|p| &p.county).into(),
                Thing::Reference => of(|p| &p.iota).into(),
            };
            let name = match thing {
                Thing::Reference => "Island",
                thing => thing.label(),
            };
            (!text.is_empty()).then_some((name, text, marks))
        });
        let count = (width / 124.0).floor().max(2.0);
        let each = (width - (count - 1.0) * GAP) / count;
        let tiles = tiles.map(|(name, text, marks)| {
            let (words, new) = worth(marks, tuned);
            column()
                .flex_none()
                .w(px(each.floor()))
                .px(px(9.0))
                .py(px(6.0))
                .rounded(px(theme().radius))
                .bg(rgb(hue().section))
                .child(title(name))
                .child(bold(raw(text)).truncate())
                .child(
                    div()
                        .text_size(px(small()))
                        .text_color(rgb(if new { hue().selected } else { hue().text_dim }))
                        .child(words),
                )
        });
        row()
            .flex_none()
            .flex_wrap()
            .items_stretch()
            .gap(px(GAP))
            .children(tiles)
    }

    /// The other facts under a few names. A group without any is left out.
    fn fact_groups(&self, f: &Facts) -> Vec<(&'static str, Vec<Fact>)> {
        let mut way: Vec<Fact> = Vec::new();
        let about = if f.exact { "" } else { "About " };
        if let Some(short) = f.way {
            let words = |w: Way| format!("{about}{}, {:.0}\u{b0}", units::exactly(w.km), w.bearing);
            way.push(("Way", words(short).into(), None));
            way.push(("Long way", words(short.long()).into(), None));
        }
        if let Some(place) = f.place.filter(|_| f.exact) {
            way.push(("Coordinates", raw(place_words(place)), None));
        }
        if let Some(place) = f.place {
            let sun = self.sun_there(place).into_iter();
            way.extend(sun.map(|(name, words)| (name, words.into(), None)));
        }
        if let Some(number) = f.dxcc {
            way.push(("DXCC number", raw(number.to_string()), None));
            if let Some(place) = self.most_wanted(number) {
                let words = format!("Number {place} at Club Log");
                way.push(("Most wanted", words.into(), None));
            }
        }
        let of_country = self.country_facts(&f.call).into_iter();
        way.extend(of_country.map(|(name, text)| (name, raw(text), None)));
        let members = &f.members;
        let nobody = Person::default();
        let p = f.person.as_deref().unwrap_or(&nobody);
        let either = |a: &str, b: &str| raw(if a.is_empty() { b } else { a });
        let plain = |name, text: &str| (name, raw(text), None);
        way.push(plain("DOK", &p.dok));
        way.push(plain("ARRL section", &p.arrl_section()));
        way.push(plain("Equipment", &p.rig));

        let license = vec![
            plain("Class", &p.class),
            plain("Licensed since", &p.licensed),
            plain("Valid until", &p.expires),
            plain("Previous callsign", &p.previous),
            plain("Born", &p.born.map_or(String::new(), |y| y.to_string())),
        ];
        let clubs = vec![
            plain("Clubs", &p.clubs),
            plain("10-10", &p.ten_ten),
            ("SKCC", either(&members.skcc, &p.skcc), None),
            ("FISTS", either(&members.fists, &p.fists), None),
        ];

        let yes = |known: Option<bool>| match known {
            Some(true) => "Yes",
            Some(false) => "No",
            None => "",
        };
        // The lists of the services know it better than what somebody typed into a callbook years ago.
        let lotw = match members.lotw {
            Some(0) => "Yes".into(),
            Some(day) => format!("Last upload {}", day_words(day)),
            None => yes(p.lotw).to_string(),
        };
        let eqsl = match members.eqsl {
            true => "Yes, checked by eQSL",
            false => yes(p.eqsl),
        };
        let club_log = match (members.club_log, members.oqrs) {
            (true, true) => "Yes, cards can be asked for there (OQRS)",
            (true, false) => "Yes",
            _ => "",
        };
        let cards = vec![
            plain("QSL through", &p.manager),
            ("LoTW", lotw.into(), None),
            ("eQSL", eqsl.into(), None),
            ("Club Log", club_log.into(), None),
            ("Bureau", yes(p.bureau).into(), None),
            ("Direct", yes(p.direct).into(), None),
            ("Notes", raw(&p.qsl_note), link_in(&p.qsl_note)),
        ];
        let all = [
            ("Place and equipment", way),
            ("License", license),
            ("Cards and confirmations", cards),
            ("Members of", clubs),
        ];
        let all = all.map(|(name, mut facts)| {
            facts.retain(|f| !f.1.is_empty());
            (name, facts)
        });
        all.into_iter().filter(|g| !g.1.is_empty()).collect()
    }

    fn fact_group(name: &'static str, facts: Vec<Fact>, cx: &mut Context<Self>) -> Div {
        column()
            .flex_none()
            .min_w_0()
            .gap(px(3.0))
            .child(title(name))
            .child(Self::fact_lines(facts, cx))
    }

    fn fact_lines(facts: Vec<Fact>, cx: &mut Context<Self>) -> Div {
        let lines = facts.into_iter().map(|(name, text, link)| {
            let value = div().flex_1().min_w_0().child(text);
            row()
                .id(name)
                .items_start()
                .w_full()
                .py(px(either(7.0, 3.0)))
                .gap(px(GAP))
                .border_b_1()
                .border_color(rgb(hue().line))
                .child(dim(name).flex_none().w(px(116.0)))
                .map(|d| match link {
                    Some(link) => d
                        .cursor_pointer()
                        .child(value.text_color(rgb(hue().text_strong)).underline())
                        .on_click(Self::act(cx, move |s| s.open_person_link(&link))),
                    None => d.child(value),
                })
        });
        let lines: Vec<_> = lines.collect();
        column().w_full().children(lines)
    }

    /// What somebody writes about themselves, and what was noted the last time.
    fn person_about(&self, facts: &Facts, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut all = Vec::new();
        let Some(person) = facts.person.as_deref() else {
            return all;
        };
        if !person.comment.is_empty() {
            all.push(
                group([
                    title("Comment from the last contact").into_any_element(),
                    div().child(raw(&person.comment)).into_any_element(),
                ])
                .into_any_element(),
            );
        }
        if !person.about.is_empty() {
            let long = person.about.chars().count() > BEGINNING;
            let text = match long && !self.lookup.all_about {
                true => {
                    let begin: String = person.about.chars().take(BEGINNING).collect();
                    let end = begin.rfind(' ').unwrap_or(begin.len());
                    format!("{}\u{2026}", &begin[..end])
                }
                false => person.about.clone(),
            };
            let label = if self.lookup.all_about {
                "Less"
            } else {
                "Read on"
            };
            let more = long.then(|| {
                let more = button("all about", label, false).flex_none();
                let more = more.on_click(Self::act(cx, |s| {
                    s.lookup.all_about = !s.lookup.all_about;
                }));
                row().child(more).into_any_element()
            });
            let lines = text.lines().map(|l| div().child(raw(l)));
            let lines: Vec<_> = lines.collect();
            let text = column().children(lines).into_any_element();
            let title = title("In their own words").into_any_element();
            all.push(group([title, text].into_iter().chain(more)).into_any_element());
        }
        all
    }

    fn earlier_contacts(&self, facts: &Facts, cx: &mut Context<Self>) -> Div {
        let lines = facts.earlier.iter().take(EARLIER);
        let lines = lines.filter_map(|id| self.contact_by_id(id)).map(|c| {
            let id = c.id.clone();
            row()
                .id(SharedString::from(format!("earlier {id}")))
                .w_full()
                .min_h(px(tap(30.0)))
                .gap(px(GAP))
                .border_b_1()
                .border_color(rgb(hue().line))
                .cursor_pointer()
                .child(div().flex_1().min_w_0().truncate().child(joined([
                    c.date.clone(),
                    c.band.clone(),
                    c.mode.clone(),
                ])))
                .child(dim(c.card).flex_none())
                .on_click(Self::act(cx, move |s| {
                    s.close_person_sheet();
                    match s.phone.on {
                        true => s.open_logged(&id),
                        false => s.show_award_contact(&id),
                    }
                }))
                .into_any_element()
        });
        let lines: Vec<_> = lines.collect();
        let count = match facts.earlier.len() {
            0 => "No contact yet".into(),
            1 => "1 contact".to_string(),
            n if n > EARLIER => format!("{n} contacts, the last {EARLIER}"),
            n => format!("{n} contacts"),
        };
        let head = dim(count).flex_none().text_size(px(small()));
        group(std::iter::once(head.into_any_element()).chain(lines))
    }

    /// HamQTH asks for this in its terms, and it is good to know in any case.
    fn person_sources(&self, facts: &Facts) -> Option<AnyElement> {
        let names = facts.sources.iter().map(|s| match s {
            Source::HamQth => "HamQTH.com",
            source => source.label(),
        });
        let names: Vec<_> = names.map(|n| t(n).to_string()).collect();
        (!names.is_empty()).then(|| {
            dim(format!("Data provided by {}", raw(names.join(", "))))
                .flex_none()
                .text_size(px(small()))
                .into_any_element()
        })
    }

    /// Copies where letters go, as it stands on an envelope.
    pub fn copy_person_address(&mut self) {
        let call = self.lookup.shown.clone().unwrap_or_default();
        let person = self.found_person(&call).map(|f| f.person.clone());
        let lines = person.map_or(Vec::new(), |p| p.mail.lines());
        match lines.is_empty() {
            true => self.say("No callbook knows the address"),
            false => self.copy = Some(lines.join("\n")),
        }
    }
}

/// On which bands and in which kinds of modes something was worked.
fn band_table(name: &'static str, places: &Places, width: f32) -> Div {
    let has = |band: &str| places.iter().any(|p| p.0 == band);
    let shown: Vec<_> = bands()
        .into_iter()
        .filter(|b| *b != "All" && (USUAL.contains(b) || has(b)))
        .collect();
    let first = 58.0;
    let cell = ((width - first) / shown.len().max(1) as f32).clamp(15.0, 46.0);
    let short = |band: &str| match band {
        "Satellite" => "Sat".to_string(),
        band => band.replace(" m", "").replace(" cm", "c"),
    };
    let head = shown.iter().map(|band| {
        row()
            .flex_none()
            .w(px(cell))
            .justify_center()
            .text_size(px(if cell < 30.0 { 10.0 } else { small() }))
            .child(raw(short(band)))
    });
    let head = row()
        .text_color(rgb(hue().text_dim))
        .child(div().flex_none().w(px(first)))
        .children(head);
    let lines = Class::ALL.map(|class| {
        let cells = shown.iter().map(|band| {
            let status = places.iter().find(|p| p.0 == *band && p.1 == class);
            let status = status.map_or(Status::New, |p| p.2);
            row()
                .flex_none()
                .w(px(cell))
                .h(px(20.0))
                .justify_center()
                .child(mark(status, 12.0))
        });
        let cells: Vec<_> = cells.collect();
        // A picture says nothing to somebody who cannot see it.
        let worked = places.iter().filter(|p| p.1 == class);
        let worked: Vec<_> = worked
            .map(|p| format!("{} {}", t(p.0), t(p.2.label())))
            .collect();
        let words = match worked.is_empty() {
            true => t("nothing yet").to_string(),
            false => worked.join(", "),
        };
        row()
            .id(SharedString::from(format!("{name} {}", class.label())))
            .named(format!("{}: {words}", t(class.label())))
            .child(
                dim(class.label())
                    .flex_none()
                    .w(px(first))
                    .text_size(px(small())),
            )
            .children(cells)
            .into_any_element()
    });
    let sample = |status: Status, text: &'static str| {
        row()
            .gap(px(5.0))
            .child(mark(status, 10.0))
            .child(dim(text).text_size(px(small())))
    };
    let title = row()
        .gap(px(12.0))
        .child(title(name).flex_1())
        .child(sample(Status::Worked, "Worked"))
        .child(sample(Status::Confirmed, "Confirmed"));
    column()
        .flex_none()
        .gap(px(2.0))
        .child(title)
        .child(head)
        .children(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_links_in_what_people_write() {
        let note = "Cards through OQRS (https://clublog.org/logsearch/Q1ABC), please.";
        let link = "https://clublog.org/logsearch/Q1ABC";
        assert_eq!(link_in(note).as_deref(), Some(link));
        assert_eq!(
            page("www.example.com").as_deref(),
            Some("https://www.example.com")
        );
        assert_eq!(
            page("http://example.com/a").as_deref(),
            Some("http://example.com/a")
        );
        // Nothing that a click could start.
        for text in [
            "",
            "none",
            "see my page",
            "file:///etc/x.txt",
            "javascript:a.b",
        ] {
            assert_eq!(page(text), None, "{text}");
        }
    }

    #[test]
    fn says_what_is_new() {
        let marks = |ever, band, mode| Marks {
            ever,
            band,
            mode,
            slot: mode,
        };
        let (new, worked, confirmed) = (Status::New, Status::Worked, Status::Confirmed);
        assert_eq!(worth(marks(new, new, new), true), ("New", true));
        assert_eq!(worth(marks(worked, new, new), true).0, "New on this band");
        assert_eq!(
            worth(marks(worked, worked, new), true).0,
            "New in this mode"
        );
        assert_eq!(worth(marks(worked, new, new), false).0, "Not confirmed");
        assert_eq!(worth(marks(confirmed, worked, worked), true).0, "Confirmed");
    }

    #[test]
    fn writes_places_with_letters() {
        assert_eq!(place_words((-33.5, -70.25)), "33.5000 S, 70.2500 W");
        assert_eq!(day_words(20261224), "2026-12-24");
    }
}
