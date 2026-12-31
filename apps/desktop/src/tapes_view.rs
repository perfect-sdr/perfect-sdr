// SPDX-License-Identifier: MPL-2.0

//! What the list of recordings and the player have in common on a computer, a tablet and a phone.

use gpui::{
    Bounds, Context, Div, MouseButton, MouseDownEvent, Pixels, Stateful, canvas, div, fill, point,
    px, rgb, size,
};
use perfect_sdr_engine::iso;

use crate::playback::{Found, size_text, time_text};
use crate::station::*;
use crate::tapes::*;
use crate::theme::*;
use crate::words::{prelude::*, raw};

/// Name and what else there is to say about a recording, without the day.
pub fn line_words(found: &Found) -> (String, String) {
    let place = found.place();
    let time = &clock_at(found.begun())[..5];
    let kind = match found.center {
        Some(_) => "spectrum",
        None => "sound",
    };
    let size = size_text(found.size);
    match (found.own_name(), place) {
        (Some(name), Some(place)) => (
            raw(name).to_string(),
            format!("{time}, {place}, {kind}, {size}"),
        ),
        (Some(name), None) => (raw(name).to_string(), format!("{time}, {kind}, {size}")),
        (None, Some(place)) => (place, format!("{time}, {kind}, {size}")),
        (None, None) => (
            crate::playback::title(&crate::playback::stem(&found.path)),
            format!("{time}, {kind}, {size}"),
        ),
    }
}

/// How long it is, or why nobody can tell.
pub fn length_words(found: &Found) -> String {
    match found.seconds {
        Some(seconds) => time_text(seconds),
        None if found.unread => "\u{2026}".into(),
        None => "Cannot be played".into(),
    }
}

fn wraps() -> Div {
    row().flex_none().flex_wrap().gap(px(5.0))
}

impl Station {
    /// Stands before a recording while several are selected.
    pub fn mark_of(&self, found: &Found) -> Option<Div> {
        self.tapes.marking.then(|| {
            let on = self.tapes.marked.contains(&found.path);
            row()
                .flex_none()
                .justify_center()
                .size(px(20.0))
                .rounded(px(5.0))
                .border_1()
                .border_color(rgb(hue().text_dim))
                .when(on, |d| {
                    d.bg(rgb(hue().selected))
                        .child(icon("check", 14.0, hue().selected_text))
                })
        })
    }

    /// Above the list: the recorder, what is looked for, the order, the folders, and what is done with several.
    pub fn tape_tools(&self, cx: &mut Context<Self>) -> Div {
        column()
            .flex_none()
            .gap(px(7.0))
            .child(self.recorder_strip(cx))
            .child(self.library_tools(cx))
    }

    /// The recorder can also stand beside the library on the wide screen.
    pub(crate) fn library_tools(&self, cx: &mut Context<Self>) -> Div {
        let tapes = &self.tapes;
        let find = row()
            .flex_none()
            .gap(px(5.0))
            .child(div().flex_1().min_w_0().child(self.field(
                FIND,
                "Find by title, note, frequency\u{2026}",
                cx,
            )))
            .child(
                button("sort recordings", "Sort", tapes.sorting)
                    .on_click(Self::act(cx, |s| s.tapes.sorting = !s.tapes.sorting)),
            )
            .child(
                button("select recordings", "Select", tapes.marking)
                    .on_click(Self::act(cx, Self::toggle_marking)),
            )
            .children(self.info("Select recordings", cx));
        let order = self.option(SORT);
        let orders = tapes.sorting.then(|| {
            wraps().children(SORTS.map(|o| {
                button(o, o, o == order).on_click(Self::act(cx, move |s| {
                    s.set_option(SORT, o);
                    s.tapes.sorting = false;
                }))
            }))
        });
        let folders = (!tapes.folders.is_empty()).then(|| {
            let main = button("main folder", "Main folder", tapes.folder.is_empty())
                .on_click(Self::act(cx, |s| s.show_folder(String::new())));
            let own = tapes.folders.iter().enumerate().map(|(i, name)| {
                let to = name.clone();
                button(("own folder", i), raw(name), *name == tapes.folder)
                    .on_click(Self::act(cx, move |s| s.show_folder(to.clone())))
            });
            let own: Vec<_> = own.collect();
            let empty = !tapes.folder.is_empty() && self.player.found.is_empty();
            wraps().child(main).children(own).children(empty.then(|| {
                button("delete folder", "Delete this folder", false).on_click(Self::act(cx, |s| {
                    let result = s.delete_empty_folder();
                    s.tell(result);
                }))
            }))
        });
        column()
            .flex_none()
            .gap(px(7.0))
            .child(find)
            .children(orders)
            .children(folders)
            .children(tapes.marking.then(|| self.marked_tools(cx)))
    }

    /// What is done with the selected recordings.
    fn marked_tools(&self, cx: &mut Context<Self>) -> Div {
        let tapes = &self.tapes;
        let none = tapes.marked.is_empty();
        let go = |way: Way, cx: &mut Context<Self>| {
            let (id, label) = match way {
                Way::Move => ("move recordings", "Move to\u{2026}"),
                _ => ("copy recordings", "Copy to\u{2026}"),
            };
            let on = tapes.going == Some(way);
            button(id, label, on).on_click(Self::act(cx, move |s| {
                s.tapes.going = (!on).then_some(way);
            }))
        };
        let buttons = wraps()
            .when(none, |d| d.child(dim("Touch what you want to select")))
            .when(!none, |d| {
                let count = format!("{} selected", tapes.marked.len());
                d.child(row().flex_none().child(count))
            })
            .child(
                button("select all", "All or none", false).on_click(Self::act(cx, Self::mark_all)),
            )
            .child(go(Way::Copy, cx))
            .child(go(Way::Move, cx))
            .child(
                button("delete recordings", "Delete", false)
                    .on_click(Self::act(cx, Self::ask_delete_marked)),
            );
        let going = tapes.going.map(|way| {
            let main = self.recordings_folder();
            let to = main.clone();
            let first = (!tapes.folder.is_empty()).then(|| {
                button("to main folder", "Main folder", false)
                    .on_click(Self::act(cx, move |s| s.bring_marked(way, to.clone())))
            });
            let others = tapes.folders.iter().enumerate();
            let others = others.filter(|(_, name)| **name != tapes.folder);
            let others = others.map(|(i, name)| {
                let to = main.join(name);
                button(("to folder", i), raw(name), false)
                    .on_click(Self::act(cx, move |s| s.bring_marked(way, to.clone())))
            });
            let others: Vec<_> = others.collect();
            // On a phone and a tablet the files leave the app through Share and Files.
            let anywhere = (!cfg!(target_os = "ios")).then(|| {
                button("to other folder", "Another folder\u{2026}", false)
                    .on_click(Self::act(cx, move |s| s.choose_tape_folder(way)))
            });
            column()
                .flex_none()
                .gap(px(7.0))
                .child(wraps().children(first).children(others).children(anywhere))
                .child(
                    row()
                        .flex_none()
                        .gap(px(5.0))
                        .child(div().flex_1().min_w_0().child(self.field(
                            NEW_FOLDER,
                            "Name of a new folder",
                            cx,
                        )))
                        .child(
                            button("make folder", "New folder", false)
                                .on_click(Self::act(cx, Self::make_typed_folder)),
                        )
                        .children(self.info(NEW_FOLDER, cx)),
                )
        });
        column()
            .flex_none()
            .gap(px(7.0))
            .child(buttons)
            .children(going)
    }

    /// Below the lines that are drawn, if there are more.
    pub fn more_tapes(&self, count: usize, cx: &mut Context<Self>) -> Option<Div> {
        (count > self.tapes.lines).then(|| {
            row().flex_none().py(px(6.0)).child(
                button("more recordings", "Show more", false)
                    .on_click(Self::act(cx, |s| s.tapes.lines += LINES)),
            )
        })
    }

    /// Why the list is empty although there are recordings, or `None`.
    pub fn nothing_found(&self) -> Option<&'static str> {
        if !self.player.found.is_empty() {
            return Some("No recording has these words");
        }
        (!self.tapes.folder.is_empty()).then_some("This folder is empty")
    }

    /// The loudness of the open recording from its start to its end. A click goes there, a pull chooses a part.
    pub fn tape_picture(&self, height: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let columns = self.tapes.columns();
        let places = self.places.clone();
        let tape = self.tape();
        let length = tape.as_ref().map_or(0.0, |t| t.length());
        let part = |seconds: f64| (seconds / length.max(0.001)).clamp(0.0, 1.0) as f32;
        let at = tape.as_ref().map_or(0.0, |t| part(t.position()));
        let looped = self
            .tapes
            .pulled
            .or_else(|| tape.as_ref()?.looped())
            .or_else(|| self.tapes.from.map(|from| (from, from)));
        let looped = looped.map(|(a, b)| (part(a), part(b)));
        let hold = |this: &mut Self, x: Pixels| {
            this.editing = None;
            this.hold_tape(x);
        };
        div()
            .id("picture of the sound")
            .relative()
            .flex_none()
            .w_full()
            .h(px(height))
            .overflow_hidden()
            .rounded(px(6.0))
            .bg(rgb(hue().well))
            .cursor_pointer()
            .child(
                canvas(
                    move |bounds, _, _| {
                        places.borrow_mut().insert(Place::Tape, bounds);
                    },
                    move |bounds: Bounds<Pixels>, (), window, _| {
                        let (width, high) = (bounds.size.width, bounds.size.height);
                        let mut bar = |from: f32, to: f32, tall: f32, color: gpui::Hsla| {
                            let least = px(1.0);
                            let origin = point(
                                bounds.origin.x + width * from,
                                bounds.origin.y + high * ((1.0 - tall) / 2.0),
                            );
                            let area = size((width * (to - from)).max(least), high * tall);
                            window.paint_quad(fill(Bounds::new(origin, area), color));
                        };
                        if let Some((a, b)) = looped {
                            bar(
                                a,
                                b,
                                1.0,
                                gpui::Hsla::from(rgb(hue().selected)).opacity(0.35),
                            );
                        }
                        let count = COLUMNS as f32;
                        for (i, loud) in columns.iter().enumerate() {
                            let from = i as f32 / count;
                            let color = match from < at {
                                true => hue().text_strong,
                                false => hue().text_dim,
                            };
                            // Quiet speech is seen too.
                            let tall = loud.clamp(0.0, 1.0).sqrt().max(0.02) * 0.94;
                            bar(from, from + 0.7 / count, tall, rgb(color).into());
                        }
                        for edge in looped.into_iter().flat_map(|(a, b)| [a, b]) {
                            bar(
                                edge.min(0.998),
                                edge.min(0.998),
                                1.0,
                                rgb(hue().selected).into(),
                            );
                        }
                        bar(
                            at.min(0.998),
                            at.min(0.998),
                            1.0,
                            rgb(hue().transmit_text).into(),
                        );
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(Self::finger(cx, move |this, position| {
                hold(this, position.x);
                true
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    hold(this, event.position.x);
                    cx.notify();
                }),
            )
    }

    /// Below the picture: start again, the part that is repeated, and the speed.
    pub fn tape_deeds(&self, cx: &mut Context<Self>) -> Div {
        let tape = self.tape();
        let looped = tape.as_ref().and_then(|t| t.looped());
        let from = self.tapes.from;
        let words = match (looped, from) {
            (Some((a, b)), _) => Some(format!("{} to {}", time_text(a), time_text(b))),
            (None, Some(from)) => Some(format!("From {}, the end is missing", time_text(from))),
            _ => None,
        };
        let speed = self.player.sound.as_ref().map(|t| t.speed());
        let speeds = speed.map(|now| {
            wraps()
                .children(SPEEDS.map(|(name, speed)| {
                    button(name, name, (speed - now).abs() < 0.01).on_click(Self::act(
                        cx,
                        move |s| {
                            let done = s.play_at_speed(speed);
                            s.or_say(done);
                        },
                    ))
                }))
                .children(self.info("Playing speed", cx))
        });
        column()
            .flex_none()
            .gap(px(6.0))
            .child(
                wraps()
                    .child(
                        button("start again", "Start again", false)
                            .on_click(Self::act(cx, Self::start_again)),
                    )
                    .child(
                        button("from here", "From here", from.is_some())
                            .on_click(Self::act(cx, Self::loop_from_here)),
                    )
                    .child(
                        button("to here", "To here", false)
                            .on_click(Self::act(cx, Self::loop_to_here)),
                    )
                    .children((looped.is_some() || from.is_some()).then(|| {
                        button("no part", "Play everything", false)
                            .on_click(Self::act(cx, Self::no_loop))
                    }))
                    .children(
                        words.map(|w| row().flex_none().text_color(rgb(hue().text_soft)).child(w)),
                    )
                    .children(self.info("Part of the recording", cx)),
            )
            .children(speeds)
    }

    /// Everything the open recording says about itself, and fields to change it.
    pub fn tape_about(&self, cx: &mut Context<Self>) -> Div {
        let facts = self.tapes.facts();
        let fixed = [
            facts
                .frequency
                .map(|hz| format!("{} MHz", crate::screen::mhz(hz))),
            Some(facts.mode.clone()),
            facts.start.map(|s| {
                let text = iso(s).replace('T', " ").replace('Z', " UTC");
                text.trim().to_string()
            }),
            Some(raw(&facts.receiver).to_string()),
        ];
        let fixed: Vec<String> = fixed
            .into_iter()
            .flatten()
            .filter(|t| !t.is_empty())
            .collect();
        let labels = ["Title", "Note", "Callsign", "Radio", "File name"];
        let fields = labels.into_iter().zip(ABOUT).map(|(label, name)| {
            row()
                .flex_none()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_none()
                        .w(px(either(96.0, 84.0)))
                        .child(dim(label)),
                )
                .child(div().flex_1().min_w_0().child(self.field(name, "", cx)))
        });
        let fields: Vec<_> = fields.collect();
        column()
            .flex_none()
            .gap(px(6.0))
            .child(
                div()
                    .text_color(rgb(hue().text_soft))
                    .child(match fixed.is_empty() {
                        true => "The file does not say when and where it was recorded".into(),
                        false => fixed.join(", "),
                    }),
            )
            .children(fields)
            .child(
                row()
                    .flex_none()
                    .gap(px(6.0))
                    .child(
                        button("save about", "Save in the file", false)
                            .on_click(Self::act(cx, Self::save_typed_tape)),
                    )
                    .children(self.info("About the recording", cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;

    #[test]
    fn says_what_a_recording_is() {
        let found = |name: &str, center| Found {
            path: name.into(),
            changed: UNIX_EPOCH + Duration::from_secs(1_798_200_000),
            size: 1000,
            center,
            seconds: Some(3.0),
            facts: Default::default(),
            unread: false,
        };
        let sound = found("20261224_040506Z_145800000Hz_NFM.wav", None);
        assert_eq!(date_at(sound.begun()), "2026-12-24");
        let words = line_words(&sound);
        let expected = ("145.8000 MHz NFM".into(), "04:05, sound, 1 kB".into());
        assert_eq!(words, expected);
        let band = found("20261224_040506Z_137900000Hz_IQ.wav", Some(137.9e6));
        let (name, about) = line_words(&band);
        assert_eq!(name, "137.9000 MHz");
        assert!(about.contains("spectrum"));
        assert_eq!(line_words(&found("own.wav", None)).0, raw("own"));
        // A name that somebody gave comes first, and the rest is still said.
        let mut named = sound.clone();
        named.facts.title = "Net".into();
        let (name, about) = line_words(&named);
        assert_eq!(name, raw("Net"));
        assert_eq!(about, "04:05, 145.8000 MHz NFM, sound, 1 kB");
    }
}
