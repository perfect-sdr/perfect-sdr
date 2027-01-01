// SPDX-License-Identifier: MPL-2.0

//! The Rotator screen: the dials, the map, where to turn, and what the controller and other programs say. What it does is
//! in [`crate::rotor`].

use gpui::{Context, Div, Stateful, div, px, rgb, uniform_list};

use super::*;
use crate::propagation::kilometres;
use crate::reader::Rows;
use crate::rotator_map::{Kind, TURN as TURN_MAP};
use crate::rotor::{self, CALIBRATING, CALIBRATION_STEPS, View};
use crate::words::prelude::*;

/// From this width on the controls have a column of their own beside the map.
const WIDE: f32 = 1220.0;

impl Station {
    pub(super) fn rotator_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let head = self.rotator_head(cx);
        if self.is_setting_up(rotor::PAGE) {
            let items = rotor::settings(self.way(rotor::PAGE));
            let subjects = crate::set_up::subjects("Controller and cable", items);
            let body = column()
                .flex_1()
                .min_h_0()
                .px(px(tight(12.0)))
                .pb(px(tight(12.0)))
                .child(self.set_up_page(rotor::PAGE, subjects, cx));
            return vec![head.into_any_element(), body.into_any_element()];
        }
        let gap = px(tight(10.0));
        let side = sized(300.0, 270.0);
        let upright = self.is_upright();
        let three = !upright && self.window.0 >= WIDE;
        let dials = self.dials_card(cx);
        let controls = vec![
            self.goal_card(cx),
            self.headings_card(cx),
            self.after_satellite_card(cx),
        ];
        let part = column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.rotator_part(cx));
        let rolls = |id: &'static str| column().id(id).min_h_0().gap(gap).overflow_y_scroll();
        let frame = div()
            .flex()
            .flex_1()
            .min_h_0()
            .gap(gap)
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)));
        let body = if upright {
            let below = div()
                .flex()
                .flex_none()
                .h(px(self.window.1 * 0.48))
                .gap(gap)
                .child(rolls("rotator dials").flex_1().child(dials))
                .child(rolls("rotator controls").flex_1().children(controls));
            frame.flex_col().child(part).child(below)
        } else if three {
            frame
                .child(rolls("rotator dials").flex_none().w(px(side)).child(dials))
                .child(part)
                .child(
                    rolls("rotator controls")
                        .flex_none()
                        .w(px(side))
                        .children(controls),
                )
        } else {
            frame
                .child(
                    rolls("rotator dials")
                        .flex_none()
                        .w(px(side))
                        .child(dials)
                        .children(controls),
                )
                .child(part)
        };
        vec![head.into_any_element(), body.into_any_element()]
    }

    fn rotator_head(&self, cx: &mut Context<Self>) -> Div {
        let several = self.has_several_rotators();
        let rotators = self.rotators().into_iter().enumerate();
        let rotators: Vec<_> = rotators
            .filter(|_| several)
            .map(|(i, r)| {
                let label = match &r.place {
                    Some(place) if r.connected => format!("{} {place}", raw(&r.name)),
                    _ => raw(&r.name).to_string(),
                };
                pill(("rotator", i), label, r.chosen)
                    .on_click(Self::act(cx, move |s| s.choose_rotator(i)))
            })
            .collect();
        let on = self.is_on(rotor::SWITCH);
        self.head(Some("Antenna"), cx)
            .child(
                pill("back to listen", "\u{2039} Listen", false)
                    .on_click(Self::act(cx, |s| s.show(Screen::Receive))),
            )
            .child(
                row()
                    .id("rotators")
                    .flex_1()
                    .min_w_0()
                    .gap(px(tight(8.0)))
                    .overflow_x_scroll()
                    .children(rotators),
            )
            .children(self.offers_far_rotator().then(|| {
                pill("far rotator", "Use the one at the remote station", false).on_click(Self::act(
                    cx,
                    |s| {
                        let done = s.use_far_rotator();
                        s.or_say(done);
                    },
                ))
            }))
            .child(
                pictured(
                    "connect rotator",
                    "own",
                    if on { "Disconnect" } else { "Connect" },
                    false,
                )
                .on_click(Self::act(cx, |s| s.toggle(rotor::SWITCH))),
            )
            .child(
                pill("stop rotator", "Stop", false)
                    .bg(rgb(hue().transmit))
                    .text_color(rgb(0xffffff))
                    .font_weight(BOLD)
                    .on_click(Self::act(cx, |s| {
                        let done = s.stop_all_rotators();
                        s.or_say(done);
                    })),
            )
            .child(self.set_up_button(rotor::PAGE, cx))
    }

    fn dials_card(&self, cx: &mut Context<Self>) -> Div {
        let raises = self.raises();
        let round = |dial: Stateful<Div>, size: f32| {
            row()
                .flex_none()
                .justify_center()
                .child(div().relative().flex_none().size(px(size)).child(dial))
        };
        let place = self.antenna_place().unwrap_or("No direction yet".into());
        let deed = |name: &'static str, label: &'static str, cx: &mut Context<Self>| {
            let run = rotor::DEEDS.iter().find(|d| d.0 == name);
            let run = run.expect("each of these is there").2;
            chip(name, label, false)
                .named(name)
                .on_click(Self::act(cx, run))
        };
        let turns = vec![
            deed("Turn left", "10° left", cx),
            deed("Turn right", "10° right", cx),
        ];
        let rises = vec![
            deed("Lower antenna", "5° down", cx),
            deed("Raise antenna", "5° up", cx),
        ];
        let more = vec![
            deed("Turn around", "Turn around", cx),
            deed("Park the rotator", "Park", cx),
        ];
        // What comes first while the rotator is not there: connecting it, or saying where it is.
        let on = self.is_on(rotor::SWITCH);
        let there = self.rotators().iter().any(|r| r.chosen && r.connected);
        let first = (!there).then(|| {
            let connect = chip("connect rotator here", "Connect", MAIN)
                .named("Connect the rotator")
                .on_click(Self::act(cx, |s| s.toggle(rotor::SWITCH)));
            let set_up = chip("set up rotator here", "Set up", on)
                .named("Set up the rotator")
                .on_click(Self::act(cx, |s| s.set_up(rotor::PAGE, true)));
            match on {
                true => columns(1, vec![set_up]),
                false => columns(2, vec![connect, set_up]),
            }
        });
        card()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(
                self.label("Antenna", "Rotator dials", cx)
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim)),
            )
            .child(
                bold(place)
                    .text_size(px(letters(22.0)))
                    .line_height(px(wide(28.0)))
                    .text_color(rgb(hue().text_strong)),
            )
            .child(dim(self.rotator_words()).whitespace_normal())
            .children(first)
            .child(
                column()
                    .gap(px(tight(8.0)))
                    // Nothing turns while no rotator is there, and the dials say so by standing back.
                    .when(!there, |d| d.opacity(0.45))
                    .child(round(
                        self.azimuth_dial("direction", cx),
                        sized(256.0, 232.0),
                    ))
                    .child(columns(2, turns))
                    .children(
                        raises.then(|| {
                            round(self.elevation_dial("elevation", cx), sized(200.0, 180.0))
                        }),
                    )
                    .children(raises.then(|| columns(2, rises)))
                    .child(columns(2, more)),
            )
    }

    fn goal_card(&self, cx: &mut Context<Self>) -> Div {
        let words = self.goal_words();
        let there = self.rotators().iter().any(|r| r.chosen && r.connected);
        card()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(
                self.named_field("Turn to", rotor::TURN, rotor::PLACE_EXAMPLE, cx)
                    .w_full(),
            )
            .children(words.map(|w| dim(w).whitespace_normal()))
            .child(self.option_segments(rotor::PATH, cx))
            .child(columns(
                2,
                vec![
                    // The button to press first is Connect while no rotator is there.
                    chip("turn there", "Turn", there)
                        .on_click(Self::act(cx, Self::turn_antenna_as_typed)),
                    chip("turn to contact", "To the contact", false)
                        .named("Turn to the contact")
                        .on_click(Self::act(cx, |s| {
                            let done = s.turn_antenna_to_contact();
                            s.or_say(done);
                        })),
                ],
            ))
    }

    fn headings_card(&self, cx: &mut Context<Self>) -> Div {
        let all = self.headings();
        let none = all.is_empty();
        let lines: Vec<_> = all
            .into_iter()
            .enumerate()
            .map(|(i, heading)| {
                let (name, place) = (raw(&heading.name), raw(&heading.place));
                let (goal, gone) = (heading.place, heading.name);
                let same = name == place;
                row()
                    .gap(px(tight(6.0)))
                    .child(
                        chip(("heading", i), "", false)
                            .flex_1()
                            .min_w_0()
                            .justify_start()
                            .overflow_hidden()
                            .gap(px(tight(8.0)))
                            .child(bold(name.clone()))
                            .children((!same).then(|| dim(place).truncate()))
                            .named(format!("Turn the antenna to {name}"))
                            .on_click(Self::act(cx, move |s| {
                                let done = s.turn_antenna_as(&goal);
                                s.or_say(done);
                            })),
                    )
                    .child(
                        chip(("forget heading", i), "", false)
                            .px(px(tight(10.0)))
                            .child(icon("trash", wide(16.0), hue().text_soft))
                            .named(format!("Delete, {name}"))
                            .on_click(Self::act(cx, move |s| {
                                let result = s.remove_heading(&gone);
                                s.tell(result);
                            })),
                    )
            })
            .collect();
        card()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(
                self.label(rotor::HEADINGS, rotor::HEADINGS, cx)
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim)),
            )
            .children(none.then(|| {
                dim("None yet. Type a place above, or turn the antenna, and keep it under a name.")
                    .whitespace_normal()
            }))
            .children(lines)
            .child(
                self.named_field("Name", rotor::HEADING, "Such as Japan", cx)
                    .w_full(),
            )
            .child(columns(
                1,
                vec![
                    chip("keep heading", "Keep this direction", false)
                        .on_click(Self::act(cx, Self::add_typed_heading)),
                ],
            ))
    }

    fn after_satellite_card(&self, cx: &mut Context<Self>) -> Div {
        card()
            .flex_none()
            .py(px(tight(4.0)))
            .gap(px(0.0))
            .child(self.switch_row("Follow the satellite", rotor::FOLLOW, cx))
            .child(
                self.switch_row(rotor::PARK_AFTER, rotor::PARK_AFTER, cx)
                    .border_b_0(),
            )
    }

    /// The map, the countries, the log or the other programs, whichever is chosen.
    fn rotator_part(&self, cx: &mut Context<Self>) -> Div {
        let view = self.looks.view;
        let views = Self::segments("rotator views", View::ALL, Some(view), cx, |s, v| {
            s.looks.view = v;
        });
        let above = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(8.0)))
            .child(views);
        let page = card().flex_1().min_h_0();
        match view {
            View::Map => {
                let above = above.children(self.map_buttons(cx));
                let map = self.antenna_map(cx);
                page.child(above)
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .rounded(px(tight(8.0)))
                            .overflow_hidden()
                            .child(map),
                    )
                    .child(dim(self.pointed_words()).flex_none().text_size(px(small())))
            }
            View::Countries => page.child(above).child(self.antenna_country_part(cx)),
            View::Log => page.child(above).child(self.rotator_log_part(cx)),
            View::Programs => page.child(above).child(self.rotator_programs_part(cx)),
        }
    }

    fn map_buttons(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let map = &self.looks.map;
        let kinds = [(Kind::World, "World"), (Kind::GreatCircle, "Great circle")];
        let kinds = Self::segments("map kinds", kinds, Some(map.kind()), cx, |s, k| {
            s.looks.map.set_kind(k);
        });
        let small = |id: &'static str, label: String, name: &'static str| {
            chip(id, label, false).named(name).px(px(tight(11.0)))
        };
        let around = map.kind() == Kind::GreatCircle;
        let switch = |label: &'static str, key: &'static str, cx: &mut Context<Self>| {
            chip(key, label, self.is_on(key)).on_click(Self::act(cx, move |s| s.toggle(key)))
        };
        let mut all = vec![
            kinds,
            small("smaller", "\u{2212}".into(), "Smaller")
                .on_click(Self::act(cx, |s| s.looks.map.zoom(false))),
            small(
                "whole map",
                format!("{:.0} %", map.percent()),
                "Show the whole map",
            )
            .on_click(Self::act(cx, |s| s.looks.map.reset())),
            small("larger", "+".into(), "Larger")
                .on_click(Self::act(cx, |s| s.looks.map.zoom(true))),
        ];
        if around {
            all.push(
                small(
                    "turn map",
                    format!("Turn map {TURN_MAP:.0}°"),
                    "Turn the map",
                )
                .on_click(Self::act(cx, |s| {
                    let turned = s.looks.map.turned();
                    s.looks.map.set_turned(turned + TURN_MAP);
                })),
            );
        }
        all.extend([
            switch("Locators", rotor::FIELDS_ON_MAP, cx),
            switch("Night", rotor::NIGHT_ON_MAP, cx),
            switch("Spots", rotor::SPOTS_ON_MAP, cx),
        ]);
        #[cfg(not(target_os = "ios"))]
        if !crate::MOBILE {
            all.push(match map.has_picture() {
                true => small(
                    "no map picture",
                    "Without picture".into(),
                    "Map without picture",
                )
                .on_click(Self::act(cx, |s| {
                    s.texts.insert(rotor::PICTURE, String::new());
                    s.unsaved = true;
                })),
                false => small(
                    "map picture",
                    format!("Picture {MORE}"),
                    "Picture for the map",
                )
                .on_click(cx.listener(|s, _: &gpui::ClickEvent, _, cx| {
                    s.choose_map_picture(cx);
                })),
            });
        }
        all
    }

    fn antenna_country_part(&self, cx: &mut Context<Self>) -> Div {
        let all = std::rc::Rc::new(self.antenna_countries());
        let list = Rows::of("rotator countries", all.len());
        let (long, handle, count) = (self.takes_long_path(), list.scroll(), all.len());
        let rows = uniform_list(
            "rotator countries",
            count,
            cx.processor(move |_: &mut Self, range: std::ops::Range<usize>, _, cx| {
                list.lines(&all, range, |i, (entity, way)| {
                    let way = way.map(|w| if long { w.long() } else { w });
                    let words = way.map_or(String::new(), |w| {
                        format!("{:.0}°, {}", w.bearing.round() % 360.0, kilometres(w.km))
                    });
                    let to = entity.clone();
                    row()
                        .id(("country", i))
                        .w_full()
                        .h(px(tight(38.0)))
                        .px(px(tight(8.0)))
                        .gap(px(tight(10.0)))
                        .border_b_1()
                        .border_color(rgb(hue().line))
                        .cursor_pointer()
                        .child(div().flex_1().min_w_0().truncate().child(raw(&entity.name)))
                        .child(dim(raw(&entity.prefix)).flex_none().w(px(wide(60.0))))
                        .child(
                            div()
                                .flex_none()
                                .w(px(wide(150.0)))
                                .text_right()
                                .child(words),
                        )
                        .named(format!("Turn the antenna to {}", raw(&entity.name)))
                        .on_click(Self::act(cx, move |s| s.turn_antenna_to_country(&to)))
                })
            }),
        )
        .track_scroll(&handle);
        column()
            .flex_1()
            .min_h_0()
            .gap(px(tight(8.0)))
            .child(
                self.named_field(rotor::FOUND, rotor::FOUND, "Name or prefix", cx)
                    .w_full(),
            )
            .children((count == 0).then(|| dim("No country has these letters.")))
            .child(rows.flex_1().min_h_0())
    }

    fn rotator_log_part(&self, cx: &mut Context<Self>) -> Div {
        let lines = self.rotator_log_lines();
        let none = lines.is_empty();
        let buttons = vec![
            chip(
                rotor::FULL_LOG,
                "All diagnostics",
                self.is_on(rotor::FULL_LOG),
            )
            .on_click(Self::act(cx, |s| s.toggle(rotor::FULL_LOG))),
            chip("save rotator log", "Save", false).on_click(Self::act(cx, Self::save_rotator_log)),
            chip("clear rotator log", "Clear", false)
                .on_click(Self::act(cx, Self::clear_rotator_log)),
        ];
        let typed = row()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(
                self.named_field("Command", rotor::COMMAND, "Sent as it is typed", cx)
                    .flex_1(),
            )
            .child(
                chip("send command", "Send", false)
                    .h(px(tight(54.0)))
                    .on_click(Self::act(cx, Self::send_typed_to_rotator)),
            );
        column()
            .flex_1()
            .min_h_0()
            .gap(px(tight(8.0)))
            .child(wrap(buttons))
            .child(
                column()
                    .id("rotator log")
                    .flex_1()
                    .min_h_0()
                    .p(px(tight(8.0)))
                    .rounded(px(tight(8.0)))
                    .bg(rgb(hue().well))
                    .overflow_y_scroll()
                    .children(none.then(|| dim("Nothing was sent or received yet.")))
                    .children(lines),
            )
            .child(typed)
            .children(self.calibration_part(cx))
    }

    /// For a Yaesu controller the steps of its calibration, with their commands.
    pub fn calibration_part(&self, cx: &mut Context<Self>) -> Option<Div> {
        let raises = self.raises();
        self.calibrates_like_yaesu().then(|| {
            let sends = CALIBRATING.into_iter().filter(|c| raises || !c.2);
            let sends = sends.map(|(text, about, up)| {
                button(text, "", false)
                    .flex_none()
                    .child(format!("{text}: "))
                    .child(about)
                    .on_click(Self::act(cx, move |s| {
                        let done = s.send_to_rotator(text, up);
                        s.or_say(done);
                    }))
            });
            let sends: Vec<_> = sends.collect();
            column()
                .flex_none()
                .gap(px(tight(6.0)))
                .child(self.label("Calibrate a Yaesu", "Calibrate a Yaesu", cx))
                .child(
                    dim(CALIBRATION_STEPS)
                        .whitespace_normal()
                        .text_size(px(small())),
                )
                .child(row().flex_wrap().gap(px(tight(7.0))).children(sends))
        })
    }

    fn rotator_programs_part(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut lines = Vec::new();
        for ((switch, state), (name, port, empty)) in self.doors().into_iter().zip([
            ("As Hamlib, rotctld", rotor::HAMLIB_AT, "4533"),
            ("As PstRotator", rotor::PST_AT, "12000"),
            ("As N1MM Rotor", rotor::N1MM_AT, "12040"),
        ]) {
            lines.push(self.switch_row(name, switch, cx).into_any_element());
            lines.push(
                row()
                    .flex_none()
                    .gap(px(tight(12.0)))
                    .child(self.named_field(port, port, empty, cx).w(px(wide(170.0))))
                    .child(dim(state.unwrap_or("Closed".into())).flex_1().min_w_0())
                    .into_any_element(),
            );
        }
        lines.push(
            self.switch_row(rotor::OTHERS, rotor::OTHERS, cx)
                .into_any_element(),
        );
        let track = cfg!(windows).then(|| {
            column()
                .flex_none()
                .gap(px(tight(6.0)))
                .child(self.option_row("Track with Nova or Orbitron", rotor::TRACKER, cx))
                .child(dim(self.tracker_words()))
        });
        column()
            .id("other programs")
            .flex_1()
            .min_h_0()
            .gap(px(tight(8.0)))
            .overflow_y_scroll()
            .child(
                dim("Other programs on this computer can turn the antenna through this app, while it stays connected here.")
                    .whitespace_normal(),
            )
            .children(lines)
            .children(track)
    }
}
