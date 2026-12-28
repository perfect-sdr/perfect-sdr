// SPDX-License-Identifier: MPL-2.0

//! Everything about one contact: who it was, what was worked before, cards and online logs, and all fields. The screens
//! of computers, tablets and phones put it where they have room.

use gpui::{AnyElement, Context, Div, SharedString, Stateful, div, px, rgb};
use perfect_sdr_entity::{BANDS, Class, Kind, Qso, SATELLITE, Status};
use perfect_sdr_logbook::{Card, Contact as Entry, Online, fields};

use crate::records::Contact;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

/// The parts of the details. The card and the map are drawn by the screens.
pub const PARTS: [&str; 7] = [
    "Overview",
    "Worked before",
    "Earlier contacts",
    "QSL",
    "All fields",
    "QSL card",
    "Map",
];
pub const OVERVIEW: usize = 0;
pub const CARD: usize = 5;
pub const MAP: usize = 6;

/// Bands that a table of them always has. The others come in once somebody worked there.
const USUAL: [&str; 13] = [
    "160 m", "80 m", "60 m", "40 m", "30 m", "20 m", "17 m", "15 m", "12 m", "10 m", "6 m", "2 m",
    "70 cm",
];

/// So many earlier contacts are listed.
const EARLIER: usize = 60;

/// A name in front of a value. Values that are not there are left out.
pub type Fact = (&'static str, String);

/// "20261224" as people write it.
fn day(text: &str) -> String {
    match (text.get(..4), text.get(4..6), text.get(6..8)) {
        (Some(year), Some(month), Some(day)) => format!("{year}-{month}-{day}"),
        _ => text.into(),
    }
}

fn fact_line(label: &'static str, value: String) -> Div {
    div()
        .flex()
        .flex_none()
        .gap(px(8.0))
        .line_height(px(small() + 8.0))
        .child(dim(label).flex_none().w(px(small() * 7.6)).truncate())
        .child(div().flex_1().min_w_0().truncate().child(value))
}

/// A cell of a table of bands and modes.
fn slot(status: Status) -> Div {
    let cell = row()
        .justify_center()
        .flex_1()
        .min_w_0()
        .h(px(small() + 7.0))
        .rounded(px(3.0))
        .text_size(px(small() - 1.0));
    match status {
        Status::Confirmed => cell
            .bg(rgb(hue().selected))
            .text_color(rgb(hue().selected_text))
            .font_weight(BOLD)
            .child(div().silent("C")),
        Status::Worked => cell.bg(rgb(hue().button_lit)).child(div().silent("W")),
        Status::New => cell.bg(rgb(hue().section)),
    }
}

impl Station {
    /// The contact whose details are shown, with all its fields.
    pub fn detailed(&self) -> Option<(Contact, Entry)> {
        let c = self.contacts.get(self.contact)?;
        Some((c.clone(), self.entry(&c.id)?))
    }

    pub fn open_detail(&mut self, part: usize) {
        self.log.detail = part;
    }

    /// What one wants to know about a contact, without a search for it.
    pub fn contact_facts(&self, c: &Contact, entry: &Entry) -> Vec<Fact> {
        let column = |name: &str| self.log_value(name, c, entry);
        let text = |name: &str| raw(entry.get(name)).to_string();
        let both = |parts: [String; 3]| {
            let parts = parts.into_iter().filter(|p| !p.is_empty());
            parts.collect::<Vec<_>>().join(", ")
        };
        let after = |name: &str, unit: &str| match entry.get(name) {
            "" => String::new(),
            value => format!("{value}{unit}"),
        };
        let zone = |label: &str, name: &str| match column(name) {
            zone if zone.is_empty() => zone,
            zone => format!("{label} {zone}"),
        };
        let ended = match entry.get("TIME_OFF") {
            t if t.len() >= 4
                && t[..4] != entry.get("TIME_ON")[..4.min(entry.get("TIME_ON").len())] =>
            {
                format!(" to {}:{}", &t[..2], &t[2..4])
            }
            _ => String::new(),
        };
        let sent = match entry.sent_frequency() {
            Some(hz) if entry.is_satellite() => format!("{} MHz", hz / 1e6),
            _ => String::new(),
        };
        let way = match (self.how_far(c), self.bearing_of(c)) {
            (km, _) if km.is_empty() => String::new(),
            (km, Some(bearing)) => format!("{km}, {bearing:.0}°"),
            (km, None) => km,
        };
        let refs = ["IOTA", "POTA_REF", "SOTA_REF", "WWFF_REF", "DARC_DOK"];
        let refs: Vec<String> = refs
            .into_iter()
            .map(text)
            .filter(|r| !r.is_empty())
            .collect();
        let contest = both([
            text("CONTEST_ID"),
            both([text("STX"), text("STX_STRING"), String::new()]),
            both([text("SRX"), text("SRX_STRING"), String::new()]),
        ]);
        let all = [
            ("Name", raw(&c.name).to_string()),
            ("Place", both([text("QTH"), text("STATE"), text("CNTY")])),
            (
                "Country",
                both([column("COUNTRY"), column("CONT"), String::new()]),
            ),
            (
                "Zones",
                both([zone("CQ", "CQZ"), zone("ITU", "ITUZ"), String::new()]),
            ),
            ("Grid", c.grid.clone()),
            ("Way", way),
            ("When", format!("{} {}{ended} UTC", c.date, c.time)),
            (
                "Frequency",
                both([c.band.clone(), after("FREQ", " MHz"), c.mode.clone()]),
            ),
            ("Sent on", sent),
            (
                "Satellite",
                both([c.satellite.clone(), text("SAT_MODE"), String::new()]),
            ),
            (
                "RST",
                match (c.sent.as_str(), c.received.as_str()) {
                    ("", "") => String::new(),
                    (sent, received) => format!("{sent} / {received}"),
                },
            ),
            ("Power", after("TX_PWR", " W")),
            ("Contest", contest),
            (
                "Kind",
                match entry.is_listened() {
                    true => "Listener report".into(),
                    false => String::new(),
                },
            ),
            ("References", refs.join(", ")),
            (
                "As",
                both([c.own.clone(), c.own_grid.clone(), String::new()]),
            ),
            ("My radio", text("MY_RIG")),
            ("My antenna", text("MY_ANTENNA")),
            ("Their radio", text("RIG")),
            ("QSL via", text("QSL_VIA")),
            ("E-mail", text("EMAIL")),
            ("Comment", raw(&c.comment).to_string()),
            ("Notes", text("NOTES").replace('\n', " ")),
        ];
        all.into_iter().filter(|f| !f.1.is_empty()).collect()
    }

    /// The facts in so many columns.
    pub fn facts_part(&self, c: &Contact, entry: &Entry, beside: usize) -> Div {
        let facts = self.contact_facts(c, entry);
        let each = facts.len().div_ceil(beside).max(1);
        let mut facts = facts.into_iter();
        let columns = (0..beside).map(|_| {
            let some = facts.by_ref().take(each);
            let some: Vec<_> = some.map(|(label, value)| fact_line(label, value)).collect();
            column().flex_1().min_w_0().children(some)
        });
        div()
            .flex()
            .gap(px(18.0))
            .children(columns.collect::<Vec<_>>())
    }

    // Worked before

    /// The bands of a table: the usual ones and those that somebody was worked on.
    fn worked_bands(&self) -> Vec<&'static str> {
        let log = self.award_log();
        let used = |band: &str| log.contacts.iter().any(|q| q.band == Some(band));
        let all = BANDS.into_iter().chain([SATELLITE]);
        all.filter(|b| USUAL.contains(b) || used(b)).collect()
    }

    /// How it stands with something on each band in each kind of mode, such as with a country. The key of a country is
    /// its number.
    pub fn worked_table(&self, title: String, kind: Kind, key: &str) -> Div {
        let log = self.award_log();
        let bands = self.worked_bands();
        let head = bands.iter().map(|band| {
            let name = match *band {
                SATELLITE => "Sat.",
                band => band,
            };
            row()
                .justify_center()
                .flex_1()
                .min_w_0()
                .whitespace_nowrap()
                .text_size(px(small() - 2.0))
                .text_color(rgb(hue().text_dim))
                .child(name.trim_end_matches(" m").replace(' ', ""))
        });
        let head = row()
            .gap(px(2.0))
            .child(div().flex_none().w(px(small() * 5.2)))
            .children(head.collect::<Vec<_>>());
        let lines = [Class::Cw, Class::Phone, Class::Digital].map(|class| {
            let states: Vec<Status> = bands
                .iter()
                .map(|band| log.worked.status(kind, key, Some(band), Some(class)))
                .collect();
            let said = |wanted: Status| {
                let some = bands.iter().zip(&states).filter(|s| *s.1 == wanted);
                some.map(|s| *s.0).collect::<Vec<_>>().join(", ")
            };
            let said = format!(
                "{} {}: {}. {}: {}",
                crate::words::t(class.label()),
                crate::words::t("Confirmed"),
                said(Status::Confirmed),
                crate::words::t("Worked"),
                said(Status::Worked),
            );
            row()
                .id(SharedString::from(format!("{kind:?} {}", class.label())))
                .role(Role::Label)
                .named(raw(&said))
                .gap(px(2.0))
                .child(
                    div()
                        .flex_none()
                        .w(px(small() * 5.2))
                        .text_size(px(small() - 1.0))
                        .text_color(rgb(hue().text_dim))
                        .child(div().truncate().child(class.label())),
                )
                .children(states.iter().map(|s| slot(*s)).collect::<Vec<_>>())
        });
        let whole = log.worked.status(kind, key, None, None);
        column()
            .flex_none()
            .gap(px(2.0))
            .child(
                row()
                    .gap(px(8.0))
                    .child(div().min_w_0().truncate().child(bold(title)))
                    .child(dim(whole.label()).flex_none()),
            )
            .child(head)
            .children(lines)
    }

    /// What can be collected with a contact, with a title and the key.
    pub fn worked_kinds(&self, entry: &Entry) -> Vec<(String, Kind, String)> {
        let countries = self.countries();
        let qso = Qso::new("", entry.clone(), &countries);
        let t = crate::words::t;
        let mut all = vec![(
            entry.get("CALL").to_string(),
            Kind::Call,
            entry.get("CALL").into(),
        )];
        if let Some(number) = qso.entity {
            let name = countries
                .entity(number)
                .map_or(String::new(), |e| e.name.clone());
            all.push((name, Kind::Entity, number.to_string()));
        }
        for (label, kind) in [
            ("Continent", Kind::Continent),
            ("CQ zone", Kind::CqZone),
            ("ITU zone", Kind::ItuZone),
            ("Grid", Kind::Grid),
            ("State", Kind::State),
            ("Island", Kind::Iota),
            ("Park", Kind::Pota),
            ("Summit", Kind::Sota),
        ] {
            for key in qso.keys(kind) {
                all.push((format!("{} {key}", t(label)), kind, key));
            }
        }
        all
    }

    fn worked_part(&self, entry: &Entry, beside: usize) -> Vec<Div> {
        let mut tables = self.worked_kinds(entry).into_iter();
        let mut lines = vec![row().flex_none().gap(px(14.0)).children(
            [Status::Worked, Status::Confirmed].map(|s| {
                row()
                    .gap(px(6.0))
                    .child(slot(s).flex_none().w(px(24.0)))
                    .child(dim(s.label()))
            }),
        )];
        loop {
            let some: Vec<_> = tables.by_ref().take(beside).collect();
            if some.is_empty() {
                return lines;
            }
            let empty = beside - some.len();
            let some = some
                .into_iter()
                .map(|(title, kind, key)| self.worked_table(title, kind, &key).flex_1().min_w_0());
            lines.push(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(20.0))
                    .children(some.collect::<Vec<_>>())
                    .children((0..empty).map(|_| div().flex_1())),
            );
        }
    }

    // Earlier contacts

    fn earlier_part(&self, c: &Contact, narrow: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let all: Vec<usize> = (0..self.contacts.len())
            .filter(|i| self.contacts[*i].call == c.call)
            .collect();
        let count = crate::records::plural(all.len(), "contact");
        let mut lines = vec![dim(format!("{count} with {}", c.call)).into_any_element()];
        lines.extend(all.iter().take(EARLIER).map(|i| {
            let i = *i;
            let one = &self.contacts[i];
            let entry = self.entry(&one.id).unwrap_or_default();
            let cell = |text: String, wide: f32| {
                div()
                    .flex_none()
                    .w(px(small() * wide))
                    .truncate()
                    .child(text)
            };
            let state = self.log_value("CONFIRMED_BY", one, &entry);
            row()
                .id(("earlier", i))
                .flex_none()
                .min_h(px(tap(24.0)))
                .gap(px(8.0))
                .whitespace_nowrap()
                .border_b_1()
                .border_color(rgb(hue().line))
                .cursor_pointer()
                .when(i == self.contact, |d| {
                    d.font_weight(BOLD).text_color(rgb(hue().text_strong))
                })
                .child(cell(one.date.clone(), 7.0))
                .child(cell(one.time.clone(), 3.6))
                .child(cell(one.band.clone(), 4.2))
                .child(cell(one.mode.clone(), 4.2))
                .when(!narrow, |d| {
                    d.child(cell(one.mhz.clone(), 7.0))
                        .child(cell(format!("{} / {}", one.sent, one.received), 7.0))
                        .child(cell(one.own.clone(), 7.0))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(match state.is_empty() {
                            true => dim(raw(&one.comment).to_string()),
                            false => {
                                div().child(format!("{} {state}", crate::words::t("Confirmed by")))
                            }
                        }),
                )
                .on_click(Self::act(cx, move |s| {
                    s.contact = i;
                    if let Some(c) = s.contacts.get(i).filter(|_| s.phone.contact.is_some()) {
                        s.phone.contact = Some(c.id.clone());
                    }
                    s.log.follow = s.log_rows().iter().position(|r| *r == i);
                }))
                .into_any_element()
        }));
        if all.len() > EARLIER {
            lines.push(dim(format!("and {} more", all.len() - EARLIER)).into_any_element());
        }
        lines
    }

    // Cards and online logs

    fn qsl_part(
        &self,
        c: &Contact,
        entry: &Entry,
        beside: usize,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let places = [None].into_iter().chain(Online::ALL.map(Some));
        let lines = places.map(|place| {
            let name = place.map_or("Card", Online::label);
            let (sent, received) = match place {
                None => (entry.card_sent(), entry.card() == Card::Received),
                Some(place) => (entry.is_sent_to(place), entry.is_confirmed_by(place)),
            };
            let days = match place {
                None => ("QSLSDATE", Some("QSLRDATE")),
                Some(place) => (place.sent().1, place.received().map(|r| r.1)),
            };
            let mut half = |on: bool, received: bool, date: Option<&str>| {
                let id = c.id.clone();
                let what = if received { "received" } else { "sent" };
                let tick = date.map(|_| {
                    checkbox(SharedString::from(format!("{name} {what}")), on).on_click(Self::act(
                        cx,
                        move |s| {
                            let result =
                                s.mark_contacts(std::slice::from_ref(&id), place, received, !on);
                            s.tell(result);
                        },
                    ))
                });
                let date = date.map_or(String::new(), |d| day(entry.get(d)));
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.0))
                    .children(tick)
                    .child(dim(date).truncate())
            };
            let state = match place {
                Some(place) if entry.is_outdated_at(place) => "Changed since",
                Some(place) if entry.is_kept_from(place) => "Not to be sent",
                None if entry.card() == Card::None => "No card wanted",
                _ => "",
            };
            row()
                .flex_none()
                .min_h(px(tap(27.0)))
                .gap(px(8.0))
                .border_b_1()
                .border_color(rgb(hue().line))
                .child(
                    div()
                        .flex_none()
                        .w(px(small() * 6.6))
                        .truncate()
                        .child(name),
                )
                .child(half(sent, false, Some(days.0)))
                .child(half(received, true, days.1))
                .child(dim(state).flex_none())
        });
        let lines: Vec<_> = lines.collect();
        let head = || {
            row()
                .flex_none()
                .gap(px(8.0))
                .text_color(rgb(hue().text_dim))
                .child(div().flex_none().w(px(small() * 6.6)))
                .child(div().flex_1().child("Sent"))
                .child(div().flex_1().child("Received"))
        };
        let each = lines.len().div_ceil(beside);
        let mut lines = lines.into_iter();
        let columns = (0..beside).map(|_| {
            let some: Vec<_> = lines.by_ref().take(each).collect();
            column().flex_1().min_w_0().child(head()).children(some)
        });
        let mut all = vec![
            div()
                .flex()
                .flex_none()
                .gap(px(24.0))
                .children(columns.collect::<Vec<_>>()),
        ];
        let more = [
            "QSL_SENT_VIA",
            "QSL_RCVD_VIA",
            "QSL_VIA",
            "QSLMSG",
            "QSLMSG_RCVD",
            "ADDRESS",
            "CREDIT_SUBMITTED",
            "CREDIT_GRANTED",
            "AWARD_GRANTED",
        ];
        let more = more.into_iter().filter(|n| !entry.get(n).is_empty());
        let more = more.map(|name| {
            let value = raw(fields::meaning(name, entry.get(name))).replace('\n', ", ");
            row()
                .flex_none()
                .gap(px(8.0))
                .child(
                    dim(fields::label(name))
                        .flex_none()
                        .w(px(small() * 11.0))
                        .truncate(),
                )
                .child(div().flex_1().min_w_0().child(value))
        });
        let more: Vec<_> = more.collect();
        if !more.is_empty() {
            all.push(column().flex_none().gap(px(2.0)).children(more));
        }
        all
    }

    // The parts

    /// The buttons for the parts, for all or without those that the screen shows anyway.
    pub fn detail_buttons(&self, parts: &[usize], cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let open = match parts.contains(&self.log.detail) {
            true => self.log.detail,
            false => OVERVIEW,
        };
        let some = parts.iter().map(|part| {
            let part = *part;
            let id = SharedString::from(format!("detail {}", PARTS[part]));
            button(id, PARTS[part], part == open)
                .flex_none()
                .on_click(Self::act(cx, move |s| s.open_detail(part)))
        });
        some.collect()
    }

    /// One of the parts in this width, apart from the card and the map.
    pub fn detail_part(&self, part: usize, width: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some((c, entry)) = self.detailed() else {
            return vec![dim("There is no contact yet.").into_any_element()];
        };
        let beside = ((width / 420.0) as usize).clamp(1, 3);
        let any = |parts: Vec<Div>| {
            parts
                .into_iter()
                .map(IntoElement::into_any_element)
                .collect()
        };
        match PARTS[part] {
            "Worked before" => any(self.worked_part(&entry, beside)),
            "Earlier contacts" => self.earlier_part(&c, width < 520.0, cx),
            "QSL" => any(self.qsl_part(&c, &entry, beside.min(2), cx)),
            "All fields" => any(self.fields_part(beside, cx)),
            _ => {
                let beside = ((width / 290.0) as usize).clamp(1, 3);
                let country = self.worked_kinds(&entry).into_iter().take(2);
                let tables = country.map(|(title, kind, key)| self.worked_table(title, kind, &key));
                let tables = column()
                    .flex_1()
                    .min_w_0()
                    .gap(px(10.0))
                    .children(tables.collect::<Vec<_>>());
                let turn = self.turn_to_buttons(&c.call, &c.grid, cx);
                let mut parts: Vec<AnyElement> = turn
                    .into_iter()
                    .map(IntoElement::into_any_element)
                    .collect();
                parts.extend(match beside {
                    1 => vec![
                        self.facts_part(&c, &entry, 1).into_any_element(),
                        self.sound_part(&c.id, &entry, cx).into_any_element(),
                        tables.into_any_element(),
                    ],
                    _ => vec![
                        div()
                            .flex()
                            .gap(px(22.0))
                            .child(
                                self.facts_part(&c, &entry, beside - 1)
                                    .flex_grow(beside as f32 - 1.0)
                                    .flex_basis(px(0.0))
                                    .min_w_0(),
                            )
                            .child(tables)
                            .into_any_element(),
                        self.sound_part(&c.id, &entry, cx).into_any_element(),
                    ],
                });
                parts
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_days_as_people_do() {
        assert_eq!(day("20261224"), "2026-12-24");
        assert_eq!(day(""), "");
        assert_eq!(day("2026"), "2026");
    }

    #[test]
    fn the_parts_are_where_the_screens_look() {
        assert_eq!(
            (PARTS[OVERVIEW], PARTS[CARD], PARTS[MAP]),
            ("Overview", "QSL card", "Map")
        );
        assert!(USUAL.iter().all(|b| BANDS.contains(b)));
    }
}
