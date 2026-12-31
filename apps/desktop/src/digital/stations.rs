// SPDX-License-Identifier: MPL-2.0

//! Who is on the air: the list of the stations, which looks the same for FT8, text, Morse code and packets.

use gpui::{Context, Div, SharedString, Stateful, div, px, rgb};

use super::jobs::Job;
use super::kit::*;
use super::parts::{Page, Side};
use super::tabs::WHOLE;
use super::*;
use crate::cluster::{Worked, age};
use crate::ft8;

/// Rows that are drawn at most.
const ROWS: usize = 200;
/// Own packets that are kept.
const POSTED: usize = 200;
/// From this width on the parts of a row stand in columns.
const COLUMNS: f32 = 560.0;
/// So near to the marked place a signal is the chosen one, in Hz.
const NEAR: f64 = 20.0;

/// A packet of one's own. `to` is empty for everybody.
#[derive(Clone, Debug)]
pub struct Posted {
    pub time: f64,
    pub to: String,
    pub text: String,
}

/// One station of the list.
struct Entry {
    id: SharedString,
    call: String,
    /// Where it is.
    place: SharedString,
    /// What it does or says.
    words: SharedString,
    /// Lit bars, and the strength beside them.
    strength: Option<(usize, String)>,
    mark: Option<(SharedString, u32)>,
    /// Anything at the right end.
    end: Option<Stateful<Div>>,
    chosen: bool,
    loud: bool,
    faint: bool,
}

/// So many of the four bars are lit for a strength in dB, where each begins at one of these.
fn bars_of(db: f32, steps: [f32; 3]) -> usize {
    1 + steps.iter().filter(|s| db >= **s).count()
}

fn worked_mark(worked: Worked) -> Option<(SharedString, u32)> {
    let words = match worked {
        Worked::Here => "In your logbook",
        Worked::Elsewhere => "Worked before",
        Worked::New => return None,
        other => other.label(),
    };
    Some((words.into(), worked.color()))
}

fn joined(parts: impl IntoIterator<Item = String>) -> SharedString {
    let parts: Vec<_> = parts.into_iter().filter(|p| !p.is_empty()).collect();
    parts.join(", ").into()
}

impl Entry {
    /// `wide` puts the parts into columns, otherwise they stand in two lines.
    fn row(self, wide_: bool) -> Stateful<Div> {
        let name = format!("{}, {}", raw(&self.call), self.words);
        let call = bold(raw(&self.call))
            .flex_none()
            .whitespace_nowrap()
            .text_color(rgb(match self.faint {
                true => hue().text_dim,
                false => hue().text_strong,
            }));
        let place = || {
            let place = dim(self.place.clone());
            let place = place.min_w_0().truncate().text_size(px(small()));
            (!self.place.is_empty()).then_some(place)
        };
        let words = div()
            .min_w_0()
            .truncate()
            .when(self.faint, |d| d.text_color(rgb(hue().text_dim)))
            .child(self.words.clone());
        let strength = self.strength.map(|(lit, db)| {
            row()
                .flex_none()
                .gap(px(tight(6.0)))
                .child(bars(lit))
                .when(wide_, |d| d.child(div().w(px(wide(30.0))).child(db)))
        });
        let mark = self.mark.map(|(words, color)| mark(words, color));
        let base = row()
            .id(self.id)
            .flex_none()
            .min_h(px(sized(54.0, 42.0)))
            .px(px(tight(10.0)))
            .gap(px(tight(10.0)))
            .cursor_pointer()
            .border_b_1()
            .border_color(rgb(hue().line))
            .map(|d| match (self.chosen, self.loud) {
                (true, _) => d
                    .bg(rgb(hue().row_selected))
                    .rounded(px(tight(8.0)))
                    .pressed(true),
                (_, true) => d.bg(rgb(hue().button)),
                _ => d.hover(|d| d.bg(rgb(hue().header))),
            })
            .named(name);
        match wide_ {
            true => base
                .child(
                    column()
                        .flex_none()
                        .w(px(wide(170.0)))
                        .child(call)
                        .children(place()),
                )
                .child(words.flex_1())
                .children(strength)
                .child(
                    row()
                        .flex_none()
                        .w(px(wide(150.0)))
                        .overflow_hidden()
                        .children(mark),
                )
                .child(
                    row()
                        .flex_none()
                        .justify_end()
                        .w(px(wide(72.0)))
                        .children(self.end),
                ),
            false => base
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(row().gap(px(tight(6.0))).child(call).children(place()))
                        .child(words.text_size(px(small() + 1.0))),
                )
                .children(strength)
                .children(mark)
                .children(self.end),
        }
    }
}

impl Station {
    /// The list with its head. `width` is that of the list.
    pub fn stations_part(&self, width: f32, more: Div, cx: &mut Context<Self>) -> Div {
        // On a phone on its side the waterfall is beside the list.
        let has_columns = !phone() && width > wide(COLUMNS);
        let content = match (self.job(), self.digital.side) {
            (Job::Quick, _) if self.is_wspr() => self.wspr_stations(has_columns, cx),
            (Job::Quick, _) if self.is_choosing_ft8() || self.digital.all_messages => {
                let lines = match (phone(), self.is_choosing_ft8()) {
                    (true, _) => self.ft8_messages_phone(cx),
                    (_, true) => self.ft8_needed(cx),
                    _ => self.ft8_messages(width, cx),
                };
                column().flex_1().min_h_0().child(lines)
            }
            (Job::Quick, _) => self.quick_stations(has_columns, cx),
            (Job::Places, Side::Signals) => self.packet_stations(has_columns, cx),
            (_, Side::Signals) => self.text_stations(cx),
            (_, side) => self.digital_side_content(side, cx),
        };
        card()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                row()
                    .flex_none()
                    .flex_wrap()
                    .gap(px(tight(6.0)))
                    .when(!phone(), |d| {
                        d.child(heading("Who is on the air").mr(px(tight(6.0))))
                    })
                    .when(!phone(), |d| d.child(div().flex_1()))
                    .child(more.when(phone(), |d| d.w_full())),
            )
            .child(content)
    }

    /// The rows with something to read if there are none.
    fn listed(
        &self,
        name: &'static str,
        rows: Vec<Stateful<Div>>,
        empty: &'static str,
        below: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let is_empty = rows.is_empty();
        let list = column()
            .id(name)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children((is_empty && !empty.is_empty()).then(|| dim(empty).p(px(tight(6.0)))))
            .children(rows);
        column()
            .flex_1()
            .min_h_0()
            .gap(px(tight(6.0)))
            .child(self.scrolls(name, list, cx))
            .children(below)
    }

    /// Everybody in the channel of FT8 with what they do now.
    fn quick_stations(&self, has_columns: bool, cx: &mut Context<Self>) -> Div {
        let chosen = self.ft8_partner();
        let sends = self.is_ft8_sending();
        let rows = self.ft8_stations().into_iter().take(ROWS).map(|heard| {
            let id = heard.id;
            let call = heard.call.clone();
            let mark = match (heard.worth.needed(), heard.worked) {
                _ if heard.for_me => Some(("For you".into(), hue().accent)),
                (Some(words), _) => Some((words.into(), hue().rare)),
                (_, ft8::Worked::Same) => worked_mark(Worked::Here),
                (_, ft8::Worked::Before) => worked_mark(Worked::Elsewhere),
                _ => None,
            };
            let may_answer = call.is_some() && (heard.cq || heard.for_me) && !sends;
            let end = may_answer.then(|| {
                small_chip(format!("answer {id}"), "Answer", false).on_click(Self::act(
                    cx,
                    move |s| {
                        s.choose_station(id);
                        s.press_ft8_answer();
                    },
                ))
            });
            let km = heard.km.map(crate::units::exactly);
            Entry {
                id: format!("station {}", heard.call.as_deref().unwrap_or(&heard.text)).into(),
                chosen: call.is_some() && call == chosen,
                call: call.unwrap_or("?".into()),
                place: joined(heard.country.clone().into_iter().chain(km)),
                words: self.ft8_deed(heard).into(),
                strength: Some((
                    bars_of(heard.snr, [-18.0, -10.0, -2.0]),
                    heard.report().replace('-', "\u{2212}"),
                )),
                mark,
                end,
                loud: heard.for_me,
                faint: !heard.cq && !heard.for_me,
            }
            .row(has_columns)
            .on_click(Self::act(cx, move |s| s.choose_station(id)))
        });
        let rows: Vec<_> = rows.collect();
        let words = match self.is_on(ft8::READ) {
            true => "Nobody yet. A slot lasts 15 seconds in FT8 and 7.5 in FT4.",
            false => "",
        };
        self.listed("stations", rows, words, None, cx)
    }

    /// Everybody who was read in WSPR, the newest signal of each.
    fn wspr_stations(&self, has_columns: bool, cx: &mut Context<Self>) -> Div {
        let mut known = HashSet::new();
        let newest = self.wspr_heard().filter(|s| known.insert(s.call.as_str()));
        let rows = newest.take(ROWS).map(|seen| {
            let km = seen.km.map(crate::units::exactly);
            let time = crate::station::clock_at(seen.start);
            let time = time.get(..5).unwrap_or(&time).to_string();
            let words = [time, seen.grid.clone(), seen.power()].join(" \u{b7} ");
            Entry {
                id: format!("station {}", seen.call).into(),
                chosen: false,
                call: seen.call.clone(),
                place: joined(seen.country.clone().into_iter().chain(km)),
                words: raw(&words),
                strength: Some((
                    bars_of(seen.snr, [-26.0, -18.0, -10.0]),
                    format!("{:+.0}", seen.snr).replace('-', "\u{2212}"),
                )),
                mark: None,
                end: None,
                loud: false,
                faint: false,
            }
            .row(has_columns)
        });
        let rows: Vec<_> = rows.collect();
        let words = match self.is_on(ft8::READ) {
            true => "Nobody yet. A turn of WSPR lasts two minutes.",
            false => "",
        };
        self.listed("stations", rows, words, None, cx)
    }

    /// Chooses a station of the list. On a phone its talk opens.
    pub(super) fn choose_station(&mut self, id: u64) {
        if self.ft8_chosen().is_none_or(|h| h.id != id) {
            self.choose_heard(id);
        }
        self.digital.page = Page::Talk;
    }

    /// All signals of the mode in the band, the lowest frequency first.
    fn text_stations(&self, cx: &mut Context<Self>) -> Div {
        let is_on = self.reads_band();
        let can = self.can_read_band();
        let rx = self.receivers.get(self.selected_on(Screen::Digital));
        let shift = rx.map_or(0.0, |r| r.frequency - r.received());
        let shown = rx.map_or(0.0, |r| self.shown_offset(r));
        let tabs = &self.digital.tabs;
        let here = self.signal_place(tabs.open, tabs.active);
        let stations = self.reading_of(WHOLE).filter(|_| is_on && can);
        let stations = stations.map_or(&[][..], |r| &r.stations);
        // Only the nearest one is the chosen one.
        let far = |hz: f64| here.map_or(f64::INFINITY, |h| (h - hz - shift).abs());
        let near = stations.iter().map(|s| (s.number, far(s.hz)));
        let near = near.min_by(|a, b| a.1.total_cmp(&b.1));
        let near = near.filter(|n| n.1 < NEAR).map(|n| n.0);
        let mut rows = Vec::new();
        for station in stations.iter().take(ROWS) {
            let hz = station.hz + shift;
            let call = words::calls(&station.text).pop();
            let call = call.map(|c| station.text[c].to_uppercase());
            let known = call.as_ref().map(|c| self.known_call(c));
            let on_air = mhz(hz + shown);
            let taken = call.clone();
            rows.push(
                Entry {
                    id: format!("signal {}", station.number).into(),
                    place: match &known {
                        Some(known) => joined([known.country.clone(), on_air.clone()]),
                        None => SharedString::default(),
                    },
                    call: call.unwrap_or(on_air),
                    words: raw(tail(&station.text, 60)),
                    strength: station
                        .snr
                        .map(|s| (bars_of(s, [6.0, 12.0, 18.0]), format!("{s:.0}"))),
                    mark: known.and_then(|k| worked_mark(k.worked)),
                    end: None,
                    chosen: near == Some(station.number),
                    loud: self.alarm_in(&station.text),
                    faint: station.quality < SURE,
                }
                .row(false)
                .on_click(Self::act(cx, move |s| s.talk_at(hz, taken.as_deref()))),
            );
        }
        let words = match (can, is_on) {
            (false, _) => "This mode is read one signal at a time. Press one in the waterfall.",
            (_, false) => "Only the signal is read that you press in the waterfall.",
            _ => "Looking for signals",
        };
        let switch = (can && !is_on).then(|| {
            row().child(
                small_chip(BAND, "List everybody", false)
                    .on_click(Self::act(cx, Self::toggle_band_reading)),
            )
        });
        self.listed("stations", rows, words, switch, cx)
    }

    /// Reads and answers a station of the list. Its callsign goes into the contact, unless somebody typed another one.
    fn talk_at(&mut self, hz: f64, call: Option<&str>) {
        self.set_digital_place(self.digital.tabs.active, hz);
        self.digital.page = Page::Talk;
        let typed = self.text("Call").trim().to_uppercase();
        let is_free = typed.is_empty() || typed == self.digital.pressed;
        if let Some(call) = call.filter(|_| is_free) {
            self.take_word(words::Field::Call, call);
            self.digital.pressed = self.text("Call").trim().to_uppercase();
        }
    }

    pub(super) fn packets_heard(&self) -> &[HeardPacket] {
        let reading = self.reading_of(self.digital.tabs.chosen().id);
        reading.map_or(&[], |r| &r.packets)
    }

    /// Whether a packet is a message for the own callsign, with any number behind it.
    fn is_packet_for_me(&self, heard: &HeardPacket) -> bool {
        let Some(PacketKind::Message { to, .. }) = heard.report.as_ref().map(|r| &r.kind) else {
            return false;
        };
        let own = self.text("Callsign").trim().to_uppercase();
        let bare = |call: &str| call.split('-').next().unwrap_or("").trim().to_uppercase();
        !own.is_empty() && bare(to) == bare(&own)
    }

    /// The last packet of every station, the newest first.
    fn packet_stations(&self, has_columns: bool, cx: &mut Context<Self>) -> Div {
        let home = self.sky.home();
        let now = now();
        let mut seen = HashSet::new();
        let mut rows = Vec::new();
        for heard in self.packets_heard().iter().rev() {
            let mine = self.is_packet_for_me(heard);
            let from = sender(heard);
            if self.digital.only_mine && !mine || !seen.insert(from.clone()) {
                continue;
            }
            let (kind, way) = kind_and_way(heard, home);
            let chosen = self.digital.packets_of.as_deref() == Some(&from);
            let end = dim(age(now - seconds(heard)))
                .id(SharedString::from(format!("age {from}")))
                .flex_none()
                .whitespace_nowrap()
                .text_size(px(small()));
            let station = from.clone();
            rows.push(
                Entry {
                    id: format!("packets of {from}").into(),
                    call: from,
                    place: joined([kind, way]),
                    words: said_words(heard).into(),
                    strength: None,
                    mark: mine.then(|| ("For you".into(), hue().accent)),
                    end: Some(end),
                    chosen,
                    loud: mine,
                    faint: false,
                }
                .row(has_columns)
                .on_click(Self::act(cx, move |s| {
                    s.texts.insert(crate::outgoing::TO, station.clone());
                    s.digital.packets_of = Some(station.clone());
                    s.digital.page = Page::Talk;
                })),
            );
            if rows.len() == ROWS {
                break;
            }
        }
        self.listed(
            "stations",
            rows,
            "Nobody yet. Cars, weather stations and people send every few minutes.",
            None,
            cx,
        )
    }

    pub fn note_posted(&mut self, to: &str, text: &str) {
        let posted = &mut self.digital.posted;
        if posted.len() == POSTED {
            posted.remove(0);
        }
        posted.push(Posted {
            time: now(),
            to: to.trim().to_uppercase(),
            text: text.into(),
        });
    }

    /// What is above the list: which stations, and the buttons for the rest. `more` is the last of them.
    pub fn stations_choice(&self, more: Option<Stateful<Div>>, cx: &mut Context<Self>) -> Div {
        let one = |id: String, label: &'static str, on: bool| small_chip(id, label, on);
        let line = row().flex_none().gap(px(tight(5.0)));
        let line = match self.job() {
            // A beacon calls nobody, so there is nothing to choose among.
            Job::Quick if self.is_wspr() => line,
            Job::Quick => {
                let shown = self.option(ft8::SHOWN);
                let choices = ft8::SHOWN_CHOICES.iter().map(|c| {
                    let label = if *c == "CQ" { "Calling" } else { c };
                    one(format!("shown {c}"), label, shown == *c)
                        .on_click(Self::act(cx, move |s| s.set_option(ft8::SHOWN, c)))
                });
                line.children(choices.collect::<Vec<_>>())
                    .children(self.info(ft8::SHOWN, cx))
                    .when(self.is_choosing_ft8(), |d| {
                        d.child(
                            one("choose needed".into(), "Done", false)
                                .on_click(Self::act(cx, Self::choose_ft8_needed)),
                        )
                    })
            }
            job => {
                let side = self.digital.side;
                let mine = self.digital.only_mine;
                let is_now = side == Side::Signals;
                let mut now = |label: &'static str, on: bool, only: bool| {
                    one(format!("shown {label}"), label, on).on_click(Self::act(cx, move |s| {
                        s.digital.only_mine = only;
                        s.show_digital_side(Side::Signals);
                    }))
                };
                let first = match job {
                    Job::Places => vec![
                        now("All", is_now && !mine, false),
                        now("For me", is_now && mine, true),
                    ],
                    _ => vec![now("Now", is_now, false)],
                };
                line.children(first)
                    .child(
                        one("shown Earlier".into(), "Earlier", side == Side::History)
                            .on_click(Self::act(cx, |s| s.show_digital_side(Side::History))),
                    )
                    .child(
                        one("shown alarms".into(), "Alarms", side == Side::Alarms)
                            .on_click(Self::act(cx, |s| s.show_digital_side(Side::Alarms))),
                    )
            }
        };
        let spring = phone().then(|| div().flex_1());
        line.children(spring).children(more)
    }
}

/// Who sent a packet.
pub(super) fn sender(heard: &HeardPacket) -> String {
    match &heard.report {
        Some(report) => report.from.clone(),
        None => heard.packet.from.to_string(),
    }
}

/// What a station is, such as a car, and how far away in which direction.
pub(super) fn kind_and_way(heard: &HeardPacket, home: Option<Location>) -> (String, String) {
    let Some(report) = &heard.report else {
        return Default::default();
    };
    let kind = report.symbol.and_then(symbol_name).unwrap_or_default();
    let way = home.zip(report.place).map(|(home, place)| {
        let (km, direction) = way_to(home, place.latitude, place.longitude);
        format!("{} {}", crate::units::exactly(km), compass(direction))
    });
    (kind.into(), way.unwrap_or_default())
}

/// What a packet says, without who sent it and where that is.
pub(super) fn said_words(heard: &HeardPacket) -> String {
    let (_, words) = shown_words(heard, None);
    let Some(report) = &heard.report else {
        return words;
    };
    let kind = report.symbol.and_then(symbol_name).unwrap_or_default();
    let place = report.place;
    let place = place.map(|p| format!("{:.3}\u{b0}, {:.3}\u{b0}", p.latitude, p.longitude));
    let parts = [kind.to_string(), place.unwrap_or_default()];
    let mut words = words;
    for part in parts.iter().filter(|p| !p.is_empty()) {
        let with_comma = format!("{part}, ");
        words = match words.contains(&with_comma) {
            true => words.replacen(&with_comma, "", 1),
            false => words.replacen(part.as_str(), "", 1),
        };
    }
    match words.trim_end_matches(", ") {
        "" => "Tells where it is".into(),
        words => words.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strong_signal_has_more_bars() {
        let steps = [6.0, 12.0, 18.0];
        let lit = [0.0, 6.0, 13.0, 30.0].map(|db| bars_of(db, steps));
        assert_eq!(lit, [1, 2, 3, 4]);
    }
}
