// SPDX-License-Identifier: MPL-2.0

//! The rotator on a phone: the dials, where to turn, the map and the log, one below the other.

use gpui::{AnyElement, Context, div, px, rgb};

use super::Page;
use super::kit::*;
use crate::propagation::kilometres;
use crate::rotator_map::{Kind, TURN as TURN_MAP};
use crate::rotor::{self, View};
use crate::station::*;
use crate::theme::*;
use crate::words::{prelude::*, raw};

/// Countries that are shown before one types.
const FIRST: usize = 40;

impl Station {
    pub fn rotator_phone(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let settings = chip_icon("rotator settings", "dsp", false)
            .w(px(HIGH))
            .named(crate::set_up::TAB)
            .on_click(Self::act(cx, |s| s.open_settings(rotor::PAGE)));
        // Turning by hand is the first page. Turning to a place and each list have a page of their own, and Stop is
        // below all of them.
        let part = self.phone.page;
        let title = match part {
            Page::RotatorTurn => self.small_title("Turn to", None, cx),
            Page::RotatorView => {
                let view = self.looks.view;
                let name = View::ALL
                    .into_iter()
                    .find(|v| v.0 == view)
                    .map_or("", |v| v.1);
                self.small_title(name, None, cx)
            }
            _ => self.small_title("Antenna", Some(settings), cx),
        };
        let mut content = Vec::new();
        if part == Page::Home {
            if self.has_several_rotators() {
                let all = self.rotators().into_iter().enumerate();
                let all = all.map(|(i, r)| {
                    chip(("rotator", i), raw(&r.name), r.chosen)
                        .on_click(Self::act(cx, move |s| s.choose_rotator(i)))
                });
                content.push(strip("rotators", all.collect::<Vec<_>>()).into_any_element());
            }
            let place = self.antenna_place().unwrap_or("No direction yet".into());
            content.push(
                column()
                    .flex_none()
                    .px(px(SIDES))
                    .py(px(6.0))
                    .child(
                        bold(place)
                            .text_size(px(24.0))
                            .line_height(px(32.0))
                            .text_color(rgb(hue().text_strong)),
                    )
                    .child(dim(self.rotator_words()))
                    .into_any_element(),
            );
            content.push(self.switch_line("Connected", rotor::SWITCH, cx));
            if self.offers_far_rotator() {
                content.push(
                    self.deed_line("Use the one at the remote station", "", cx, |s| {
                        let done = s.use_far_rotator();
                        s.or_say(done);
                    }),
                );
            }
            let raises = self.raises();
            let room = (area.0.min(area.1) - 40.0).min(380.0);
            let size = if raises { room * 0.5 } else { room * 0.8 };
            let direction = self.azimuth_dial("direction", cx);
            let elevation = raises.then(|| self.elevation_dial("elevation", cx));
            content.push(
                row()
                    .flex_none()
                    .justify_center()
                    .gap(px(10.0))
                    .py(px(8.0))
                    .child(div().relative().flex_none().size(px(size)).child(direction))
                    .children(
                        elevation.map(|e| div().relative().flex_none().size(px(size)).child(e)),
                    )
                    .into_any_element(),
            );
            let deeds = [
                ("Turn left", "10° left", false),
                ("Turn right", "10° right", false),
                ("Lower antenna", "5° down", true),
                ("Raise antenna", "5° up", true),
                ("Turn around", "Turn around", false),
                ("Park the rotator", "Park", false),
            ];
            let deeds = deeds.into_iter().filter(|d| raises || !d.2);
            let deeds = deeds.map(|(name, label, _)| {
                let run = rotor::DEEDS.iter().find(|d| d.0 == name);
                let run = run.expect("each of these is there").2;
                chip(name, label, false)
                    .named(name)
                    .on_click(Self::act(cx, run))
            });
            content.push(chip_grid(deeds.collect(), 2));
            content.push(
                entry("turn to a place")
                    .min_h(px(60.0))
                    .child(two_lines(
                        "Turn to",
                        "A place, a callsign, a kept direction",
                    ))
                    .child(more(""))
                    .on_click(Self::act(cx, |s| s.open_page(Page::RotatorTurn)))
                    .into_any_element(),
            );
            let views = View::ALL
                .into_iter()
                // Nothing else runs on a phone that could ask.
                .filter(|v| v.0 != View::Programs || !crate::MOBILE);
            for (view, name) in views {
                content.push(
                    entry(name)
                        .min_h(px(60.0))
                        .child(div().flex_1().min_w_0().child(name))
                        .child(more(""))
                        .on_click(Self::act(cx, move |s| {
                            s.looks.view = view;
                            s.open_page(Page::RotatorView);
                        }))
                        .into_any_element(),
                );
            }
            content.push(caption("Satellites").into_any_element());
            content.push(self.switch_line("Follow the satellite", rotor::FOLLOW, cx));
            content.push(self.switch_line(rotor::PARK_AFTER, rotor::PARK_AFTER, cx));
        }
        if part == Page::RotatorTurn {
            content.push(
                self.typing_line("Place", rotor::TURN, "JN58, call, 245 30", cx)
                    .into_any_element(),
            );
            if let Some(words) = self.goal_words() {
                content.push(remark(words).into_any_element());
            }
            content.push(self.option_line("Path", rotor::PATH, cx));
            content.push(chip_grid(
                vec![
                    chip("turn there", "Turn", MAIN)
                        .on_click(Self::act(cx, Self::turn_antenna_as_typed)),
                    chip("turn to contact", "To the contact", false)
                        .named("Turn to the contact")
                        .on_click(Self::act(cx, |s| {
                            let done = s.turn_antenna_to_contact();
                            s.or_say(done);
                        })),
                ],
                2,
            ));

            content.push(caption(rotor::HEADINGS).into_any_element());
            for (i, heading) in self.headings().into_iter().enumerate() {
                let (name, place) = (raw(&heading.name), raw(&heading.place));
                let (goal, gone) = (heading.place, heading.name);
                content.push(
                    entry(("heading", i))
                        .child(bold(name.clone()).flex_none())
                        .child(dim(place).flex_1().min_w_0().truncate())
                        .child(
                            row()
                                .id(("forget heading", i))
                                .flex_none()
                                .justify_center()
                                .size(px(HIGH))
                                .child(icon("trash", 18.0, hue().text_soft))
                                .named(format!("Delete, {name}"))
                                .on_click(cx.listener(move |s, _: &gpui::ClickEvent, _, cx| {
                                    // The line below it would turn the antenna.
                                    cx.stop_propagation();
                                    let result = s.remove_heading(&gone);
                                    s.tell(result);
                                    cx.notify();
                                })),
                        )
                        .named(format!("Turn the antenna to {name}"))
                        .on_click(Self::act(cx, move |s| {
                            let done = s.turn_antenna_as(&goal);
                            s.or_say(done);
                        }))
                        .into_any_element(),
                );
            }
            content.push(
                self.typing_line("Name", rotor::HEADING, "Such as Japan", cx)
                    .into_any_element(),
            );
            content.push(self.plus_line("Keep this direction", cx, Self::add_typed_heading));
        }
        if part == Page::RotatorView {
            let view = self.looks.view;
            match view {
                View::Map => self.antenna_map_lines(area, &mut content, cx),
                View::Countries => self.antenna_country_lines(&mut content, cx),
                View::Log => self.log_lines(&mut content, cx),
                View::Programs => {
                    for (switch, state) in self.doors() {
                        content.push(self.switch_line(switch, switch, cx));
                        content.push(remark(state.unwrap_or("Closed".into())).into_any_element());
                    }
                }
            }
        }
        let page = self.rolls("rotator", title, content, cx);
        let stop = large_button("stop rotator", "Stop", false)
            .bg(rgb(hue().transmit))
            .text_color(rgb(0xffffff))
            .on_click(Self::act(cx, |s| {
                let done = s.stop_all_rotators();
                s.or_say(done);
            }));
        self.with_foot(page, [stop], cx)
    }

    fn antenna_map_lines(
        &self,
        area: (f32, f32),
        content: &mut Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) {
        let map = &self.looks.map;
        let around = map.kind() == Kind::GreatCircle;
        let mut chips = vec![
            chip("world", "World", !around)
                .on_click(Self::act(cx, |s| s.looks.map.set_kind(Kind::World))),
            chip("great circle", "Great circle", around)
                .on_click(Self::act(cx, |s| s.looks.map.set_kind(Kind::GreatCircle))),
            chip("smaller", "\u{2212}", false)
                .named("Smaller")
                .on_click(Self::act(cx, |s| s.looks.map.zoom(false))),
            chip("larger", "+", false)
                .named("Larger")
                .on_click(Self::act(cx, |s| s.looks.map.zoom(true))),
            chip("whole map", format!("{:.0} %", map.percent()), false)
                .named("Show the whole map")
                .on_click(Self::act(cx, |s| s.looks.map.reset())),
        ];
        if around {
            chips.push(
                chip("turn map", format!("Turn map {TURN_MAP:.0}°"), false).on_click(Self::act(
                    cx,
                    |s| {
                        let turned = s.looks.map.turned();
                        s.looks.map.set_turned(turned + TURN_MAP);
                    },
                )),
            );
        }
        for (label, key) in [
            ("Locators", rotor::FIELDS_ON_MAP),
            ("Night", rotor::NIGHT_ON_MAP),
            ("Spots", rotor::SPOTS_ON_MAP),
        ] {
            chips.push(
                chip(key, label, self.is_on(key)).on_click(Self::act(cx, move |s| s.toggle(key))),
            );
        }
        content.push(strip("map buttons", chips).into_any_element());
        let height = match around {
            true => area.0.min(area.1),
            false => area.0 * 0.62,
        };
        content.push(
            div()
                .relative()
                .flex_none()
                .w_full()
                .h(px(height.max(200.0)))
                .child(self.antenna_map(cx))
                .into_any_element(),
        );
        content.push(remark(self.pointed_words()).into_any_element());
        if let Some(pointed) = &self.looks.pointed {
            let place = pointed.place;
            content.push(chip_grid(
                vec![
                    chip("turn to the place", "Turn the antenna there", false)
                        .on_click(Self::act(cx, move |s| s.turn_antenna_to_map(&place))),
                ],
                1,
            ));
        }
    }

    fn antenna_country_lines(&self, content: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        content.push(
            self.typing_line("Find", rotor::FOUND, "Name or prefix", cx)
                .into_any_element(),
        );
        let (all, long) = (self.antenna_countries(), self.takes_long_path());
        let more = all.len() > FIRST;
        content.extend(
            all.into_iter()
                .take(FIRST)
                .enumerate()
                .map(|(i, (entity, way))| {
                    let way = way.map(|w| if long { w.long() } else { w });
                    let words = way.map_or(String::new(), |w| {
                        format!("{:.0}°, {}", w.bearing.round() % 360.0, kilometres(w.km))
                    });
                    let name = raw(&entity.name);
                    entry(("country", i))
                        .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                        .child(dim(words).flex_none())
                        .named(format!("Turn the antenna to {name}"))
                        .on_click(Self::act(cx, move |s| s.turn_antenna_to_country(&entity)))
                        .into_any_element()
                }),
        );
        if more {
            content.push(remark("Type a few letters to find the others.").into_any_element());
        }
    }

    fn log_lines(&self, content: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        content.push(self.switch_line("All diagnostics", rotor::FULL_LOG, cx));
        content.push(
            self.typing_line("Command", rotor::COMMAND, "Sent as it is typed", cx)
                .into_any_element(),
        );
        content.push(chip_grid(
            vec![
                chip("send command", "Send", false)
                    .on_click(Self::act(cx, Self::send_typed_to_rotator)),
                chip("save rotator log", "Save", false)
                    .on_click(Self::act(cx, Self::save_rotator_log)),
                chip("clear rotator log", "Clear", false)
                    .on_click(Self::act(cx, Self::clear_rotator_log)),
            ],
            3,
        ));
        let lines = self.rotator_log_lines();
        if lines.is_empty() {
            content.push(remark("Nothing was sent or received yet.").into_any_element());
        }
        content.push(
            column()
                .flex_none()
                .px(px(SIDES))
                .children(lines)
                .into_any_element(),
        );
        if let Some(steps) = self.calibration_part(cx) {
            content.push(steps.px(px(SIDES)).pt(px(12.0)).into_any_element());
        }
    }
}
