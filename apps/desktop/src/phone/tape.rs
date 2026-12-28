// SPDX-License-Identifier: MPL-2.0

//! What was recorded, day by day, and what will be.

use gpui::{AnyElement, Context, div, px, rgb};

use super::Page;
use super::kit::*;
use super::log::day_words;
use crate::playback::{Found, REPEAT, named, stem, time_text};
use crate::records::{Ask, FileWish};
use crate::schedule::{self, DATE, FREQUENCY, LENGTH, MODE, RECORD, START};
use crate::screen::mhz;
use crate::station::*;
use crate::tapes;
use crate::tapes_view::{length_words, line_words};
use crate::theme::*;
use crate::words::{prelude::*, raw};

const DAY: f64 = 86_400.0;
/// The lengths to choose from, in minutes. Others are a few steps away.
const LENGTHS: [u32; 12] = [5, 10, 15, 20, 30, 45, 60, 90, 120, 180, 360, 720];
/// So many days are offered.
const DAYS: usize = 90;

/// `2026-12-26` as `Sat 26 Dec`, with the word for a day that is near.
pub fn date_words(date: &str, now: f64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut parts = date.split('-').skip(1).map(|p| p.parse::<usize>().ok());
    let (Some(Some(month)), Some(Some(day))) = (parts.next(), parts.next()) else {
        return date.to_string();
    };
    let Some(month) = month.checked_sub(1).and_then(|m| MONTHS.get(m)) else {
        return date.to_string();
    };
    match date {
        d if d == date_at(now) => format!("Today, {day} {month}"),
        d if d == date_at(now + DAY) => format!("Tomorrow, {day} {month}"),
        _ => format!("{day} {month}"),
    }
}

/// Another time of the day so many minutes later or earlier.
fn moved(time: &str, minutes: i32) -> String {
    let mut parts = time
        .split(':')
        .map(|p| p.trim().parse::<i32>().unwrap_or(0));
    let old = parts.next().unwrap_or(0) * 60 + parts.next().unwrap_or(0);
    let new = (old + minutes).rem_euclid(24 * 60);
    format!("{:02}:{:02}", new / 60, new % 60)
}

impl Station {
    /// On a phone recordings are a page. Returns whether it was opened.
    pub fn open_recordings_page(&mut self) -> bool {
        if self.phone.on {
            self.dialog = None;
            self.phone.edits = false;
            self.open_page(Page::Recordings);
        }
        self.phone.on
    }

    pub fn has_recordings_page(&self) -> bool {
        self.phone.on && self.phone.page == Page::Recordings
    }

    pub fn recordings_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let edits = self.phone.edits;
        let edit = flat("edit recordings", if edits { "Done" } else { "Edit" })
            .on_click(Self::act(cx, |s| s.phone.edits = !s.phone.edits));
        let title = self.small_title("Recordings", Some(edit), cx);
        let time = now();
        let mut content = Vec::new();
        let mut day = String::new();
        let sides = |part: gpui::Div| part.px(px(12.0)).py(px(6.0)).into_any_element();
        if self.player.path.is_some() && self.tapes.details {
            content.push(sides(
                column()
                    .gap(px(8.0))
                    .child(self.tape_picture(64.0, cx))
                    .child(self.tape_deeds(cx))
                    .child(self.tape_about(cx)),
            ));
        }
        content.push(sides(self.tape_tools(cx)));
        let shown = self.tapes_shown();
        let (count, none) = (shown.len(), shown.is_empty());
        // In another order the days would come again and again.
        let by_day = matches!(self.option(tapes::SORT), tapes::NEWEST | "Oldest first");
        for (i, found) in shown.into_iter().take(self.tapes.lines).enumerate() {
            let its = date_at(found.begun());
            if by_day && its != day {
                content.push(caption(day_words(&its, time)).into_any_element());
                day = its;
            }
            content.push(self.recording_line(i, found, by_day, cx));
        }
        content.extend(self.more_tapes(count, cx).map(sides));
        if none {
            content.push(
                remark(self.nothing_found().unwrap_or(
                    "There are no recordings yet. Record with the red button on the page Listen.",
                ))
                .into_any_element(),
            );
        }
        if let Some(away) = self.away_lines(cx) {
            content = away;
            content.extend(
                self.place_choice(cx)
                    .map(|c| c.py(px(8.0)).into_any_element()),
            );
            content.rotate_right(1);
            let page = self.rolls("recordings", title, content, cx);
            let player = self.player_card(cx);
            return column()
                .flex_1()
                .min_h_0()
                .child(page)
                .children(player)
                .into_any_element();
        }
        if let Some(choice) = self.place_choice(cx) {
            content.insert(0, choice.py(px(8.0)).into_any_element());
        }
        content.push(caption("Planned").into_any_element());
        let plans = self.plans();
        content.extend(plans.into_iter().enumerate().map(|(i, plan)| {
            let day = date_words(&date_at(plan.start), time);
            let repeat = match plan.repeat {
                "Once" => String::new(),
                often => format!(", {}", often.to_lowercase()),
            };
            let about = format!(
                "{day} {} UTC, {} min{repeat}",
                &clock_at(plan.start)[..5],
                plan.minutes
            );
            let runs = self.is_planned_now(&plan);
            entry(("plan", i))
                .cursor_default()
                .child(two_lines(plan.what(), about))
                .children(runs.then(|| {
                    div()
                        .flex_none()
                        .text_color(rgb(hue().transmit_text))
                        .child("Now")
                }))
                .child(
                    chip(("delete plan", i), "Delete", false)
                        .on_click(Self::act(cx, move |s| s.delete_plan(&plan))),
                )
                .into_any_element()
        }));
        content.push(self.plus_line("Plan a recording", cx, Self::plan_recording));
        content.push(caption("Files").into_any_element());
        content.push(self.deed_line("Play another file", "", cx, |s| {
            s.file_wish = Some(FileWish::Recording)
        }));
        content.push(self.deed_line(self.sample_label(), "", cx, Self::play_sample));
        let folder = self.recordings_folder();
        let folder = folder.file_name().unwrap_or_default().to_string_lossy();
        content.push(
            self.deed_line("Open the folder", folder.into_owned(), cx, |s| {
                s.open_recordings = true
            }),
        );
        content.push(
            self.deed_line("How it is recorded", self.option("Audio format"), cx, |s| {
                s.open_settings("Recording")
            }),
        );
        let page = self.rolls("recordings", title, content, cx);
        let player = self.player_card(cx);
        column()
            .flex_1()
            .min_h_0()
            .child(page)
            .children(player)
            .into_any_element()
    }

    /// Touching a line plays it, touching it again ends that.
    fn recording_line(
        &self,
        i: usize,
        found: &Found,
        by_day: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let on = self.player.path.as_ref() == Some(&found.path);
        let marked = self.tapes.marked.contains(&found.path);
        let (name, mut about) = line_words(found);
        let memory = found.about().frequency.and_then(|hz| {
            let near = |m: &&crate::records::Memory| (m.frequency - hz).abs() < 500.0;
            self.memories.iter().find(near)
        });
        if let Some(memory) = memory {
            about = format!("{about}, {}", raw(&memory.name));
        }
        if !by_day {
            about = format!("{}, {about}", date_at(found.begun()));
        }
        let length = length_words(found);
        let [play, share, gone] = [(); 3].map(|()| found.path.clone());
        let edits = self.phone.edits;
        entry(("recording", i))
            .when(on || marked, |d| {
                d.bg(rgb(hue().row_selected)).pressed(true)
            })
            .children(self.mark_of(found))
            .child(two_lines(name, about))
            .when(!edits, |d| d.child(dim(length).flex_none()))
            .when(edits, |d| {
                let sharing = cfg!(target_os = "ios").then(|| {
                    chip(("share recording", i), "Share", false)
                        .on_click(Self::act(cx, move |s| s.share(&share)))
                });
                d.children(sharing)
                    .child(
                        chip(("delete recording", i), "Delete", false)
                            .on_click(Self::act(cx, move |s| {
                                s.ask(Ask::DeleteRecording(gone.clone()))
                            })),
                    )
            })
            .on_click(Self::act(cx, move |s| {
                if s.phone.edits {
                    return;
                }
                s.touch_tape(&play)
            }))
            .into_any_element()
    }

    /// What is played now, below the list.
    fn player_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tape = self.tape()?;
        let time = format!(
            "{} / {}",
            time_text(tape.position()),
            time_text(tape.length())
        );
        let press = |id: &'static str,
                     picture: &'static str,
                     run: fn(&mut Self),
                     cx: &mut Context<Self>| {
            chip_icon(id, picture, false)
                .flex_1()
                .on_click(Self::act(cx, run))
        };
        let play = if tape.is_paused() { "play" } else { "pause" };
        let hears_band = self.radio(PLAYED).is_some();
        let step =
            |id: &'static str, label: &'static str, run: fn(&mut Self), cx: &mut Context<Self>| {
                chip(id, label, false)
                    .flex_1()
                    .px(px(2.0))
                    .on_click(Self::act(cx, run))
            };
        Some(
            card()
                .my(px(8.0))
                .py(px(10.0))
                .gap(px(6.0))
                .child(
                    row()
                        .child(bold(self.short_title()).flex_1().min_w_0().truncate())
                        .child(
                            chip("tape details", "Details", self.tapes.details)
                                .on_click(Self::act(cx, |s| s.tapes.details = !s.tapes.details)),
                        )
                        .when(hears_band, |d| {
                            d.child(
                                chip("tune in it", "Tune in it", false)
                                    .on_click(Self::act(cx, Self::tune_in_recording)),
                            )
                        }),
                )
                .child(
                    row()
                        .gap(px(12.0))
                        .child(self.slider(Slider::Position, cx))
                        .child(dim(time).flex_none()),
                )
                .child(
                    row()
                        .gap(px(7.0))
                        .child(step("tape back", "\u{2212}10 s", Self::play_back, cx))
                        .child(
                            press("tape play", play, Self::toggle_playing, cx)
                                .named(if tape.is_paused() { "Play" } else { "Pause" }),
                        )
                        .child(step("tape forward", "+10 s", Self::play_forward, cx))
                        .child(
                            chip_icon("tape repeat", "loop", self.is_on(REPEAT))
                                .w(px(HIGH))
                                .on_click(Self::act(cx, |s| s.toggle(REPEAT))),
                        )
                        .child(
                            press("tape close", "close", Self::close_recording, cx)
                                .flex_none()
                                .w(px(HIGH)),
                        ),
                )
                .into_any_element(),
        )
    }

    /// What is played, in a few words.
    fn short_title(&self) -> String {
        let title = &self.tapes.facts().title;
        if !title.is_empty() {
            return raw(title).to_string();
        }
        let name = self.player.path.as_deref().map(stem).unwrap_or_default();
        match named(&name) {
            Some(n) => format!("{} {}, {}", mhz(n.hz), n.mode.unwrap_or_default(), n.time)
                .replace(" ,", ","),
            None => name,
        }
    }

    /// Listens inside the recording of a band, as if it were on the air.
    fn tune_in_recording(&mut self) {
        self.show(Screen::Receive);
        if let Err(e) = self.select_radio(PLAYED) {
            self.say(e);
        }
    }

    pub fn plan_recording(&mut self) {
        self.prepare_plan();
        self.phone.picker = None;
        self.open_page(Page::Plan);
    }

    /// A line of the plan whose value is chosen below it when it is touched.
    fn picked_line(
        &self,
        label: &'static str,
        key: &'static str,
        value: String,
        choices: impl FnOnce(&mut Context<Self>) -> Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let open = self.phone.picker == Some(key);
        let line = entry(key)
            .child(dim(label).flex_1())
            .child(bold(value))
            .child(icon(
                if open { "down" } else { "after" },
                13.0,
                hue().text_dim,
            ))
            .on_click(Self::act(cx, move |s| {
                s.editing = None;
                s.phone.picker = (!open).then_some(key);
            }));
        let mut all = vec![line.into_any_element()];
        if open {
            all.extend(choices(cx));
        }
        all
    }

    pub fn plan_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let time = now();
        let add = flat("add plan", "Add")
            .font_weight(MEDIUM)
            .on_click(Self::act(cx, |s| {
                s.editing = None;
                let result = s.keep_typed_plan();
                if s.tell(result) {
                    s.go_back();
                }
            }));
        let title = self.small_title("Plan a recording", Some(add), cx);
        let put = |key: &'static str, value: String| {
            move |s: &mut Self| {
                s.texts.insert(key, value.clone());
            }
        };
        let day = self.text(DATE).to_string();
        let start = self.text(START).to_string();
        let length = self.text(LENGTH).to_string();
        let minutes: u32 = length.trim().parse().unwrap_or(60);
        let mut content = self.picked_line(
            "Day",
            DATE,
            date_words(&day, time),
            |cx| {
                let days = (0..DAYS).map(|n| {
                    let date = date_at(time + n as f64 * DAY);
                    let name = match n {
                        0 => "Today".to_string(),
                        1 => "Tomorrow".into(),
                        _ => date_words(&date, time),
                    };
                    chip(("day", n), name, date == day).on_click(Self::act(cx, put(DATE, date)))
                });
                let days: Vec<_> = days.collect();
                vec![strip("days", days).into_any_element()]
            },
            cx,
        );
        content.extend(self.picked_line(
            "Start, UTC",
            START,
            start.clone(),
            |cx| {
                let (hour, minute) = start.split_once(':').unwrap_or(("0", "0"));
                let hours = (0..24).map(|h| {
                    let name = format!("{h:02}");
                    let on = name == hour;
                    chip(("hour", h as usize), name.clone(), on)
                        .on_click(Self::act(cx, put(START, format!("{name}:{minute}"))))
                });
                let hours: Vec<_> = hours.collect();
                let minutes = (0..12).map(|m| {
                    let name = format!("{:02}", m * 5);
                    let on = name == minute;
                    chip(("minute", m as usize), format!(":{name}"), on)
                        .on_click(Self::act(cx, put(START, format!("{hour}:{name}"))))
                });
                let minutes: Vec<_> = minutes.collect();
                let steps = [("\u{2212}1 min", -1), ("+1 min", 1)].map(|(name, by)| {
                    chip(name, name, false).on_click(Self::act(cx, put(START, moved(&start, by))))
                });
                vec![
                    chip_grid(hours, 6),
                    chip_grid(minutes, 6),
                    chip_grid(steps.into(), 2),
                ]
            },
            cx,
        ));
        content.extend(self.picked_line(
            "Length",
            LENGTH,
            format!("{length} min"),
            |cx| {
                let all = LENGTHS.map(|m| {
                    let name = match m {
                        120.. => format!("{} h", m / 60),
                        _ => format!("{m} min"),
                    };
                    chip(("length", m as usize), name, m == minutes)
                        .on_click(Self::act(cx, put(LENGTH, m.to_string())))
                });
                let steps = [("\u{2212}1 min", -1), ("+1 min", 1)].map(|(name, by)| {
                    let new = minutes.saturating_add_signed(by).clamp(1, 24 * 60);
                    chip((name, 1usize), name, false)
                        .on_click(Self::act(cx, put(LENGTH, new.to_string())))
                });
                vec![chip_grid(all.into(), 4), chip_grid(steps.into(), 2)]
            },
            cx,
        ));
        content.push(
            self.typing_line("Frequency, MHz", FREQUENCY, "145.8", cx)
                .into_any_element(),
        );
        content.push(self.option_line("Mode", MODE, cx));
        for (label, key) in [("Record", RECORD), ("Repeat", schedule::REPEAT)] {
            let chosen = self.option(key);
            let chips: Vec<_> = Self::entries(key)
                .into_iter()
                .map(|o| {
                    chip(o, o, o == chosen).on_click(Self::act(cx, move |s| s.set_option(key, o)))
                })
                .collect();
            content.push(caption(label).into_any_element());
            content.push(segments(chips).into_any_element());
        }
        if let Some(choice) = self.place_choice(cx) {
            content.insert(0, choice.py(px(8.0)).into_any_element());
        }
        content.extend(
            self.away_choices(cx)
                .map(|c| c.pt(px(12.0)).into_any_element()),
        );
        content.push(
            remark(self.away_remark().unwrap_or(format!(
                "It is {} UTC. Perfect SDR has to be open and a radio connected when the time comes. The receiver of the \
                 page Listen is tuned for it, and goes back afterwards.",
                &clock()[..5]
            )))
            .into_any_element(),
        );
        self.rolls("plan", title, content, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_have_names() {
        // 2026-12-25 12:00 UTC.
        let now = 1_798_200_000.0;
        assert_eq!(date_at(now), "2026-12-25");
        assert_eq!(date_words("2026-12-25", now), "Today, 25 Dec");
        assert_eq!(date_words("2026-12-26", now), "Tomorrow, 26 Dec");
        assert_eq!(date_words("2027-01-03", now), "3 Jan");
        assert_eq!(date_words("soon", now), "soon");
    }

    #[test]
    fn a_time_goes_around_midnight() {
        assert_eq!(moved("17:00", 1), "17:01");
        assert_eq!(moved("23:59", 1), "00:00");
        assert_eq!(moved("00:00", -1), "23:59");
    }
}
