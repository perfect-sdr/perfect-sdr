// SPDX-License-Identifier: MPL-2.0

//! Recordings: all of them on the left with what is planned, and the one that is played beside them.

use gpui::{Context, Div, div, px, rgb};

use super::*;
use crate::phone::log::day_words;
use crate::playback::{self, stem, time_text};
use crate::records::FileWish;
use crate::schedule::{DATE, FREQUENCY, LENGTH, MODE, RECORD, REPEAT, START};
use crate::screen::mhz;
use crate::tapes;
use crate::tapes_view::{length_words, line_words};
use crate::words::prelude::*;

impl Station {
    pub(super) fn recordings_screen(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let start = self.away.place.is_none() && self.player.path.is_none();
        let file = pictured(
            "other file",
            "in",
            if start { "Choose a file" } else { "Other file" },
            false,
        )
        .on_click(Self::act(cx, |s| s.file_wish = Some(FileWish::Recording)));
        let plan = pictured("plan", "cal", "Plan a recording", !start)
            .on_click(Self::act(cx, Self::show_schedule));
        let head = self
            .head(Some("Recordings"), cx)
            .child(div().flex_1())
            .child(
                pill("sample", "Sample signals", false).on_click(Self::act(cx, Self::play_sample)),
            )
            .child(
                pictured("folder", "folder", "Open in Files", false).on_click(Self::act(cx, |s| {
                    // Of the pictures only their own screen opens the folder.
                    if matches!(s.screen, Screen::Sstv | Screen::Weather) {
                        s.screen = Screen::Receive;
                    }
                    s.open_recordings = true
                })),
            );
        let (head, player) = if start {
            (head, self.recording_start(file, plan, cx))
        } else {
            (head.child(file).child(plan), self.player_part(cx))
        };
        let head = head.child(self.set_up_button("Recordings", cx));
        let upright = self.is_upright();
        let list = self.recordings_card(start, cx);
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)))
            .map(|d| match upright {
                true => d
                    .flex_col()
                    .child(player)
                    .child(list.w_full().h(gpui::relative(0.45))),
                false => {
                    let width = if self.window.0 < wide(1250.0) {
                        350.0
                    } else {
                        390.0
                    };
                    d.child(list.w(px(width))).child(player)
                }
            });
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// Keep Stop in view while the optional file and scheduling actions scroll.
    fn recording_start(
        &self,
        file: Stateful<Div>,
        plan: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let active = self.recording[0].is_some();
        let recorder = card()
            .flex_none()
            .p(px(tight(18.0)))
            .child(
                row()
                    .flex_wrap()
                    .gap(px(tight(10.0)))
                    .child(icon(
                        "rec",
                        wide(22.0),
                        if active {
                            hue().transmit_text
                        } else {
                            hue().text_soft
                        },
                    ))
                    .child(headline("Record audio"))
                    .children(
                        self.receiver()
                            .map(|r| dim(format!("{} MHz", mhz(self.on_air(r))))),
                    ),
            )
            .child(self.recorder_strip(cx));
        let task = |picture, title: &'static str, about: &'static str, action: Stateful<Div>| {
            card()
                .flex_1()
                .min_w(px(wide(255.0)))
                .p(px(tight(18.0)))
                .gap(px(tight(12.0)))
                .child(
                    row()
                        .gap(px(tight(10.0)))
                        .child(icon(picture, wide(22.0), hue().text_strong))
                        .child(headline(title)),
                )
                .child(dim(about).whitespace_normal())
                .child(div().flex_1())
                .child(row().child(action))
        };
        let tasks = row()
            .items_stretch()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(10.0)))
            .child(task(
                "folder",
                "Open a recording",
                "Play an audio file or tune within a recorded spectrum.",
                file,
            ))
            .child(task(
                "cal",
                "Scheduled recording",
                "Choose a time, frequency and duration for a single or repeating recording.",
                plan,
            ));
        let options = column()
            .id("recording actions")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(tight(12.0)))
            .child(tasks)
            .when(!self.player.found.is_empty(), |d| {
                d.child(
                    dim("Choose a recording to hear it. One of a spectrum is shown here too.")
                        .whitespace_normal(),
                )
            });
        column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(tight(10.0)))
            .child(recorder)
            .child(self.scrolls("recording actions", options, cx))
    }

    fn recordings_card(&self, start: bool, cx: &mut Context<Self>) -> Div {
        let mut lines: Vec<AnyElement> = Vec::new();
        let mut last = String::new();
        let shown = self.tapes_shown();
        let count = shown.len();
        // In another order the days would come again and again.
        let by_day = matches!(self.option(tapes::SORT), tapes::NEWEST | "Oldest first");
        for (i, found) in shown.into_iter().take(self.tapes.lines).enumerate() {
            let (name, about) = line_words(found);
            let day = date_at(found.begun());
            let about = match by_day {
                true => about,
                false => format!("{day}, {about}"),
            };
            if by_day && day != last {
                lines.push(
                    above(day_words(&day, now()))
                        .pt(px(tight(9.0)))
                        .into_any_element(),
                );
                last = day;
            }
            let on = self.player.path.as_ref() == Some(&found.path);
            let marked = self.tapes.marked.contains(&found.path);
            let path = found.path.clone();
            lines.push(
                line()
                    .id(("recording", i))
                    .px(px(tight(10.0)))
                    .cursor_pointer()
                    .when(on, |d| d.bg(rgb(hue().button)).rounded(px(tight(10.0))))
                    .when(!on, |d| d.hover(|d| d.bg(rgb(hue().header))))
                    .when(marked, |d| d.pressed(true))
                    .children(self.mark_of(found))
                    .child(two_lines(name, about))
                    .child(dim(length_words(found)).flex_none())
                    .on_click(Self::act(cx, move |s| s.touch_tape(&path)))
                    .into_any_element(),
            );
        }
        lines.extend(self.more_tapes(count, cx).map(|m| m.into_any_element()));
        if lines.is_empty() {
            let text = self.nothing_found().unwrap_or("No saved recordings yet.");
            lines.push(dim(text).py(px(tight(8.0))).into_any_element());
        }
        let away = self.away_lines(cx);
        let is_own = away.is_none();
        if let Some(away) = away {
            lines = away;
        }
        let plans = if is_own { self.plans() } else { Vec::new() };
        if !plans.is_empty() {
            lines.push(above("Planned").pt(px(tight(9.0))).into_any_element());
        }
        for (i, plan) in plans.into_iter().enumerate() {
            let when = format!(
                "{}, {} min, {}",
                plan.when(),
                plan.minutes,
                plan.repeat.to_lowercase()
            );
            let gone = plan.clone();
            lines.push(
                line()
                    .px(px(tight(10.0)))
                    .child(icon("rec", wide(21.0), hue().transmit_text))
                    .child(two_lines(plan.what(), when))
                    .child(
                        round(("delete plan", i), "trash", false)
                            .named("Delete")
                            .bg(gpui::transparent_black())
                            .on_click(Self::act(cx, move |s| s.delete_plan(&gone))),
                    )
                    .into_any_element(),
            );
        }
        let list = column()
            .id("recordings")
            .pr(px(tight(8.0)))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(lines);
        card()
            .flex_none()
            .min_h_0()
            .pt(px(tight(10.0)))
            .gap(px(tight(6.0)))
            .children(
                self.place_choice(cx)
                    .map(|c| c.flex_none().py(px(tight(8.0)))),
            )
            .children(is_own.then(|| {
                if start {
                    self.library_tools(cx)
                } else {
                    self.tape_tools(cx)
                }
            }))
            .child(self.scrolls("recordings", list, cx))
    }

    /// What is played, as large as it can be, with the buttons below it.
    fn player_part(&self, cx: &mut Context<Self>) -> Div {
        let part = column().flex_1().min_w_0().min_h_0().gap(px(tight(10.0)));
        let (Some(tape), Some(path)) = (self.tape(), self.player.path.as_ref()) else {
            return part.child(card().flex_1().items_center().justify_center().child(dim(
                "Choose a recording to hear it. One of a spectrum is shown here too.",
            )));
        };
        let found = self.player.found.iter().find(|f| f.path == *path);
        let (name, about) = match found {
            Some(found) => {
                let (name, about) = line_words(found);
                let day = day_words(&date_at(found.begun()), now());
                (name, format!("{day}, {about}"))
            }
            None => (playback::title(&stem(path)), String::new()),
        };
        let band = self.radio(PLAYED);
        let title = row()
            .flex_none()
            .h(px(tight(52.0)))
            .pl(px(tight(14.0)))
            .pr(px(tight(8.0)))
            .gap(px(tight(10.0)))
            .rounded(px(tight(14.0)))
            .bg(rgb(hue().panel))
            .child(
                bold(name)
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(hue().text_strong)),
            )
            .child(
                dim(about)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(small())),
            )
            .children(band.map(|_| {
                chip("details", "Details", self.tapes.details)
                    .on_click(Self::act(cx, |s| s.tapes.details = !s.tapes.details))
            }))
            .child(chip("close", "Close", false).on_click(Self::act(cx, Self::close_recording)));
        let signal = match band {
            Some(radio) if !self.tapes.details => self
                .pane(radio, true, cx)
                .flex_1()
                .min_h_0()
                .into_any_element(),
            // The fields are for reading and typing, so they do not get wider than a line of text.
            _ => {
                let about = column()
                    .id("about the recording")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pr(px(tight(8.0)))
                    .child(self.tape_about(cx).w_full().max_w(px(640.0)));
                card()
                    .flex_1()
                    .min_h_0()
                    .child(self.scrolls("about the recording", about, cx))
                    .into_any_element()
            }
        };
        let paused = tape.is_paused();
        let again = self.is_on(playback::REPEAT);
        let large = |id: &'static str| {
            pill(id, "", false)
                .h(px(tight(56.0)))
                .px(px(tight(20.0)))
                .bg(rgb(hue().button))
        };
        let buttons = row()
            .flex_none()
            .gap(px(tight(10.0)))
            .child(
                round("repeat", "loop", again)
                    .on_click(Self::act(cx, |s| s.toggle(playback::REPEAT))),
            )
            .child(div().flex_1())
            .child(
                large("back")
                    .child(icon("back", wide(20.0), hue().text))
                    .child("10 s")
                    .on_click(Self::act(cx, Self::play_back)),
            )
            .child(
                large("play")
                    .w(px(wide(96.0)))
                    .bg(rgb(hue().selected))
                    .child(icon(
                        if paused { "play" } else { "pause" },
                        26.0,
                        hue().selected_text,
                    ))
                    .named(if paused { "Play" } else { "Pause" })
                    .on_click(Self::act(cx, Self::toggle_playing)),
            )
            .child(
                large("ahead")
                    .child("10 s")
                    .child(icon("fwd", wide(20.0), hue().text))
                    .on_click(Self::act(cx, Self::play_forward)),
            )
            .child(div().flex_1())
            .children(band.map(|_| {
                pill("tune", "Tune inside it", false)
                    .bg(rgb(hue().button))
                    .on_click(Self::act(cx, |s| {
                        let _ = s.select_radio(PLAYED);
                        s.show_with_receiver(Screen::Receive)
                    }))
            }));
        let place = row()
            .flex_none()
            .min_h(px(tight(44.0)))
            .gap(px(tight(12.0)))
            .child(
                div()
                    .min_w(px(wide(52.0)))
                    .text_color(rgb(hue().text_strong))
                    .child(time_text(tape.position())),
            )
            .child(self.slider(Slider::Position, cx))
            .child(dim(time_text(tape.length())));
        part.child(title).child(signal).child(
            card()
                .flex_none()
                .gap(px(tight(6.0)))
                .child(self.tape_picture(tight(64.0), cx))
                .child(place)
                .child(buttons)
                .child(self.tape_deeds(cx)),
        )
    }

    pub(super) fn plan_sheet(&self, cx: &mut Context<Self>) -> Div {
        let head = row()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(headline("Plan a recording").flex_1())
            .child(
                chip("cancel", "Cancel", false)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, |s| {
                        s.tablet.sheet = None;
                        s.editing = None;
                    })),
            )
            .child(
                chip("add", "Add", MAIN)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, |s| {
                        // It stays open if something is wrong with it.
                        if s.add_typed_plan() {
                            s.tablet.sheet = None;
                            s.editing = None;
                        }
                    })),
            );
        let when = [
            self.named_field("Day, UTC", DATE, "Year-month-day", cx),
            self.named_field("Start, UTC", START, "17:00", cx),
            self.named_field("Length, min", LENGTH, "60", cx),
        ];
        let mode = Self::segments(
            "plan mode",
            Self::entries(MODE).into_iter().map(|o| (o, o)),
            Some(self.option(MODE)),
            cx,
            |s, o| s.set_option(MODE, o),
        )
        .bg(rgb(hue().panel));
        let place = self.text(FREQUENCY).trim().replace(',', ".").parse::<f64>();
        let known = place.is_ok().then(|| {
            let hz = place.unwrap_or_default() * 1e6;
            let memory = self
                .memories
                .iter()
                .find(|m| (m.frequency - hz).abs() < 1.0);
            memory.map(|m| dim(format!("{}, {}", mhz(hz), m.name)))
        });
        column()
            .child(head)
            .children(self.place_choice(cx))
            .child(columns(3, when))
            .child(self.named_field("Frequency, MHz", FREQUENCY, "145.8", cx))
            .children(known.flatten())
            .child(above("Mode"))
            .child(mode)
            .child(above("Record"))
            .child(self.option_segments(RECORD, cx).bg(rgb(hue().panel)))
            .child(above("Repeat"))
            .child(self.option_segments(REPEAT, cx).bg(rgb(hue().panel)))
            .children(self.away_choices(cx))
            .child(
                dim(self.away_remark().unwrap_or(format!(
                    "It is {} UTC. Perfect SDR has to be open and a radio connected when the time comes. The receiver of the \
                     Listen screen is tuned then, and goes back afterwards.",
                    &clock()[..5]
                )))
                .text_size(px(small()))
                .line_height(px(wide(18.0))),
            )
    }
}
