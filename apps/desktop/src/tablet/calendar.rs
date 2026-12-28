// SPDX-License-Identifier: MPL-2.0

//! The Calendar screen: what comes as a list or as a month, and the form for an appointment. A phone shows the same parts.

use gpui::{Context, div, px, rgb};

use super::*;
use crate::calendar::when;
use crate::calendar::{
    ACTS, AHEAD, DATE, FREQUENCY, Happening, MINUTES, MODE, NOTE, OPENS, RECORD, REMIND, REPEAT,
    RUN, SOUND, TIME, TITLE, TUNES, UNTIL, VIEW, VIEWS, What, ZONE, day_date, day_number, month,
};
use crate::records::FileWish;
use crate::words::prelude::*;
use crate::words::t;

const DAYS: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
/// Lines of a day in the month.
const NAMES: usize = 3;
/// Most lines of the list.
const LISTED: usize = 200;

impl Station {
    pub(super) fn calendar_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let views = VIEWS.iter().map(|v| (*v, *v));
        let chosen = Some(self.option(VIEW));
        let head = self
            .head(Some("Calendar"), cx)
            .child(Self::segments(VIEW, views, chosen, cx, |s, view| {
                s.set_option(VIEW, view)
            }))
            .child(div().flex_1())
            .child(
                pictured("import calendar", "in", "Import", false)
                    .on_click(Self::act(cx, |s| s.file_wish = Some(FileWish::Calendar))),
            )
            .child(
                pictured("export calendar", "out", "Export", false)
                    .on_click(Self::act(cx, Self::export_calendar)),
            )
            .child(
                pictured("new appointment", "plus", "New", MAIN)
                    .on_click(Self::act(cx, Self::new_appointment)),
            );
        let list = column()
            .id("calendar page")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)))
            .children(self.calendar_parts(cx));
        let body = self.scrolls("calendar page", list, cx);
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// The form if it is open, and what comes.
    pub fn calendar_parts(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut parts = Vec::new();
        if self.calendar.form.is_some() {
            parts.push(self.appointment_form(cx).into_any_element());
        }
        match self.option(VIEW) {
            "Month" => {
                let month = self.month_card(cx);
                let day = self.calendar.day.map(|day| {
                    let all = self.on_day(day);
                    let none = all.is_empty().then_some("Nothing on this day.");
                    card()
                        .flex_none()
                        .child(headline(day_date(day).to_string()))
                        .children(self.happening_rows(all, cx))
                        .children(none.map(dim))
                });
                // A phone on its side has no room below the month.
                let beside = phone() && self.window.0 > self.window.1;
                match day {
                    Some(day) if beside => parts.push(
                        row()
                            .flex_none()
                            .items_start()
                            .gap(px(8.0))
                            .child(month.flex_1().min_w_0())
                            .child(day.flex_1().min_w_0())
                            .into_any_element(),
                    ),
                    day => {
                        parts.push(month.into_any_element());
                        parts.extend(day.map(IntoElement::into_any_element));
                    }
                }
            }
            _ => parts.extend(self.day_cards(cx)),
        }
        parts.push(
            card()
                .flex_none()
                .child(self.switch_row("Sound with a reminder", SOUND, cx))
                .child(dim(format!(
                    "The times are in {}. The app has to run for reminders and for what an appointment does.",
                    self.calendar_zone_name()
                )))
                .children(self.info("Calendar files", cx))
                .into_any_element(),
        );
        parts
    }

    /// The next weeks, a card for each day.
    fn day_cards(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let now = now();
        let zone = self.calendar_zone();
        let mut all = self.happenings(now, now + AHEAD * 86_400.0);
        all.truncate(LISTED);
        if all.is_empty() {
            let words = "Nothing in the next weeks. New adds an appointment, Import reads a file of another calendar.";
            return vec![card().flex_none().child(dim(words)).into_any_element()];
        }
        let day_of = |h: &Happening| day_number(when::there(h.start.max(now), &zone).date());
        let today = day_number(when::there(now, &zone).date());
        let mut days: Vec<(i64, Vec<Happening>)> = Vec::new();
        for one in all {
            let day = day_of(&one);
            match days.last_mut() {
                Some((last, list)) if *last == day => list.push(one),
                _ => days.push((day, vec![one])),
            }
        }
        days.into_iter()
            .map(|(day, list)| {
                let name = DAYS[crate::calendar::days::weekday(day) as usize];
                let title = match day - today {
                    0 => "Today".to_string(),
                    1 => "Tomorrow".to_string(),
                    _ => format!("{}, {}", t(name), day_date(day)),
                };
                card()
                    .flex_none()
                    .gap(px(tight(2.0)))
                    .child(headline(title))
                    .children(self.happening_rows(list, cx))
                    .into_any_element()
            })
            .collect()
    }

    fn happening_rows(&self, all: Vec<Happening>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let zone = self.calendar_zone();
        let now = now();
        all.into_iter()
            .enumerate()
            .map(|(i, one)| {
                let time = |t: f64| when::hours(when::there(t, &zone));
                let hours = match (one.whole_day, one.end > one.start) {
                    (true, _) => "All day".to_string(),
                    (_, true) => format!("{}-{}", time(one.start), time(one.end)),
                    _ => time(one.start),
                };
                let picture = match one.what {
                    What::Appointment(_) => "cal",
                    What::Recording => "folder",
                    What::Pass(_) => "sat",
                };
                let runs = one.start <= now && now < one.end;
                let name = format!("{hours} {}", raw(&one.title));
                let what = one.what.clone();
                let id = SharedString::from(format!("happening {} {i}", one.start));
                line()
                    .id(id)
                    .cursor_pointer()
                    .named(name)
                    .child(icon(picture, wide(20.0), hue().text_dim))
                    .child(
                        div()
                            .flex_none()
                            .w(px(wide(96.0)))
                            .when(runs, |d| d.font_weight(BOLD))
                            .child(hours),
                    )
                    .child(two_lines(raw(&one.title), one.about))
                    .on_click(Self::act(cx, move |s| s.open_happening(&what)))
                    .into_any_element()
            })
            .collect()
    }

    /// Goes where it can be changed.
    fn open_happening(&mut self, what: &What) {
        match what {
            What::Appointment(uid) => self.edit_appointment(uid),
            What::Recording => self.show_schedule(),
            What::Pass(satellite) => {
                self.show(Screen::Satellites);
                self.tracked = *satellite;
            }
        }
    }

    fn month_card(&self, cx: &mut Context<Self>) -> Div {
        let (year, number) = self.shown_month();
        let (first, count) = month(year, number);
        let zone = self.calendar_zone();
        let today = day_number(when::there(now(), &zone).date());
        let before = i64::from(crate::calendar::days::weekday(first));
        let name = MONTHS[usize::try_from(number - 1).unwrap_or(0) % 12];
        let head = row()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(headline(format!("{} {year}", t(name))).flex_1())
            .child(
                chip("month before", "\u{2039}", false)
                    .named("The month before")
                    .on_click(Self::act(cx, |s| s.turn_month(-1))),
            )
            .child(chip("today", "Today", false).on_click(Self::act(cx, Self::show_today)))
            .child(
                chip("month after", "\u{203a}", false)
                    .named("The month after")
                    .on_click(Self::act(cx, |s| s.turn_month(1))),
            );
        // All at once: a year of appointments is only gone through one time.
        let at = |day: i64| {
            let midnight = day_date(day).to_datetime(jiff::civil::Time::midnight());
            when::moment(midnight, &zone)
        };
        let all = self.happenings(at(first), at(first + count));
        let narrow = phone();
        // Room for the number, all names and how many more there are, so that no line is squeezed.
        let (number_line, line, edge) = (wide(20.0), wide(18.0), tight(5.0));
        let height = if narrow {
            46.0
        } else {
            number_line + (NAMES + 1) as f32 * line + 2.0 * edge
        };
        let cells = (0..(before + count + 6) / 7 * 7).map(|i| {
            let day = first + i - before;
            let inside = (0..count).contains(&(day - first));
            if !inside {
                return div().id(("no day", i as usize)).flex_1();
            }
            let (start, end) = (at(day), at(day + 1));
            let mut here: Vec<&Happening> = all
                .iter()
                .filter(|h| h.start < end && (h.end > start || h.start >= start))
                .collect();
            here.sort_by_key(|h| !matches!(h.what, What::Appointment(_)));
            let shown = if narrow { 0 } else { NAMES };
            let more = here.len().saturating_sub(shown);
            let names: Vec<_> = here
                .iter()
                .take(shown)
                .map(|h| {
                    div()
                        .flex_none()
                        .truncate()
                        .text_size(px(small()))
                        .line_height(px(line))
                        .child(raw(&h.title))
                })
                .collect();
            let chosen = self.calendar.day == Some(day);
            column()
                .id(("day", i as usize))
                .flex_1()
                .min_w_0()
                .h(px(height))
                .p(px(edge))
                .rounded(px(tight(8.0)))
                .overflow_hidden()
                .cursor_pointer()
                .bg(rgb(if chosen { hue().selected } else { hue().input }))
                .named(format!(
                    "{}, {}",
                    day_date(day),
                    crate::records::plural(here.len(), "entry").replace("entrys", "entries")
                ))
                .pressed(chosen)
                .child(
                    div()
                        .flex_none()
                        .line_height(px(number_line))
                        .when(day == today, |d| {
                            d.font_weight(BOLD).text_color(rgb(hue().text_strong))
                        })
                        .child(format!("{}", day - first + 1)),
                )
                .children(names)
                .when(more > 0, |d| {
                    d.child(
                        dim(format!("+{more}"))
                            .flex_none()
                            .text_size(px(small()))
                            .line_height(px(line)),
                    )
                })
                .on_click(Self::act(cx, move |s| s.calendar.day = Some(day)))
        });
        let names = DAYS.map(|d| {
            div()
                .id(d)
                .flex_1()
                .text_size(px(small()))
                .text_color(rgb(hue().text_dim))
                .child(d)
        });
        card()
            .flex_none()
            .child(head)
            .child(columns(7, names))
            .child(columns(7, cells.collect::<Vec<_>>()))
    }

    fn appointment_form(&self, cx: &mut Context<Self>) -> Div {
        let uid = self.calendar.form.clone().unwrap_or_default();
        let there = self.appointment(&uid);
        let title = if there.is_some() {
            "Appointment"
        } else {
            "New appointment"
        };
        let pair = |a: Stateful<Div>, b: Stateful<Div>| {
            row()
                .flex_wrap()
                .gap(px(tight(10.0)))
                .child(a.flex_1().min_w(px(wide(130.0))))
                .child(b.flex_1().min_w(px(wide(130.0))))
        };
        let repeats = self.option(REPEAT);
        let days = (repeats == "Chosen days").then(|| {
            wrap(DAYS.iter().enumerate().map(|(i, name)| {
                let on = self.calendar.weekdays >> i & 1 == 1;
                chip(SharedString::from(format!("on {name}")), *name, on)
                    .on_click(Self::act(cx, move |s| s.calendar.weekdays ^= 1 << i))
            }))
        });
        let tunes = self.option(TUNES) != "Nothing";
        let macros = self
            .calendar_macros()
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                let on = self.text(RUN) == name;
                let taken = if on { String::new() } else { name.clone() };
                chip(("macro", i), raw(name), on).on_click(Self::act(cx, move |s| {
                    s.texts.insert(RUN, taken.clone());
                }))
            });
        let macros: Vec<_> = macros.collect();
        let rests = there.is_some_and(|a| a.rests);
        card()
            .flex_none()
            .child(headline(title))
            .child(self.named_field("Name", TITLE, "Evening net", cx))
            .child(pair(
                self.named_field("Date", DATE, "2026-12-24", cx),
                self.named_field("Start", TIME, "19:30", cx),
            ))
            .child(pair(
                self.named_field("Minutes", MINUTES, "0", cx),
                self.option_row("Time", ZONE, cx),
            ))
            .child(self.option_row("Repeat", REPEAT, cx))
            .children(days)
            .when(repeats != "Once", |d| {
                d.child(self.named_field("Until, if it ends", UNTIL, "2027-12-31", cx))
            })
            .child(self.option_row("Reminder", REMIND, cx))
            .child(self.named_field("Note", NOTE, "", cx))
            .child(above("When the time comes"))
            .when(rests, |d| {
                d.child(dim(
                    "This came from a file. Look at what it does before you turn it on.",
                ))
            })
            .child(self.switch_row("Do this by itself", ACTS, cx))
            .child(self.option_row("What is tuned", TUNES, cx))
            .when(tunes, |d| {
                d.child(pair(
                    self.named_field("MHz", FREQUENCY, "14.250", cx),
                    self.option_row("Mode", MODE, cx),
                ))
            })
            .child(self.option_row("Record", RECORD, cx))
            .child(self.option_row("Open", OPENS, cx))
            .child(self.named_field("Macro of the transceiver", RUN, "None", cx))
            .when(!macros.is_empty(), |d| d.child(wrap(macros)))
            .child(wrap(
                [
                    Some(
                        chip("save appointment", "Save", MAIN)
                            .on_click(Self::act(cx, Self::save_appointment)),
                    ),
                    Some(
                        chip("cancel appointment", "Cancel", false)
                            .on_click(Self::act(cx, Self::close_appointment)),
                    ),
                    there.map(|_| {
                        chip("delete appointment", "Delete", false).on_click(Self::act(
                            cx,
                            move |s| {
                                let result = s.delete_appointment(&uid);
                                s.tell(result);
                            },
                        ))
                    }),
                ]
                .into_iter()
                .flatten(),
            ))
    }
}
