// SPDX-License-Identifier: MPL-2.0

//! The menu of the antenna rotator, above the Satellites and the Listen screen. What it does is in [`crate::rotor`].

use gpui::{Context, Div, Stateful, div, px, rgb};

use super::*;
use crate::rotor;
use crate::words::prelude::*;

/// What a press can do, in lines of two.
const LINES: [[(&str, &str); 2]; 4] = [
    [("Turn left", "10° left"), ("Turn right", "10° right")],
    [("Raise antenna", "5° up"), ("Lower antenna", "5° down")],
    [
        ("Turn around", "Turn around"),
        ("Turn to the contact", "To the contact"),
    ],
    [("Park the rotator", "Park"), ("Stop the rotator", "Stop")],
];

impl Station {
    /// The locator in the line of a new contact.
    pub fn typed_grid(&self) -> Option<String> {
        Some(self.quick_line().grid).filter(|g| !g.is_empty())
    }

    /// The button that opens the menu. It is there as soon as a rotator is connected.
    pub(super) fn rotator_button(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        (self.is_on(rotor::SWITCH) && !self.has_beside(super::beside::ANTENNA)).then(|| {
            let open = self.tablet.sheet == Some(Sheet::Rotator);
            let place = self.antenna_place();
            let label = match place {
                Some(place) => format!("Antenna {place} {DOWN}"),
                None => format!("Antenna {DOWN}"),
            };
            self.sheet_button("rotator", Sheet::Rotator, pill("rotator", label, open), cx)
        })
    }

    pub(super) fn rotator_sheet(&self, cx: &mut Context<Self>) -> Div {
        let head = self.sheet_head("Antenna rotator", cx);
        let connect = self.switch_row("Connected", rotor::SWITCH, cx).border_b_0();
        let settings = columns(
            2,
            vec![
                chip("rotator screen", format!("Dials and map {MORE}"), false)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, |s| s.show(Screen::Rotator))),
                chip("rotator settings", format!("Settings {MORE}"), false)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, |s| s.open_settings(rotor::PAGE))),
            ],
        );
        let words = above(self.rotator_words()).whitespace_normal();
        if !self.is_on(rotor::SWITCH) {
            return column()
                .gap(px(tight(8.0)))
                .child(head)
                .child(words)
                .child(connect)
                .child(settings);
        }
        let place = self.antenna_place().map(|p| {
            bold(p)
                .text_size(px(letters(22.0)))
                .line_height(px(wide(28.0)))
        });
        let typed = row()
            .gap(px(tight(8.0)))
            .child(
                self.named_field("Turn to", rotor::TURN, rotor::PLACE_EXAMPLE, cx)
                    .flex_1(),
            )
            .child(
                chip("turn there", "Turn", false)
                    .h(px(tight(54.0)))
                    .on_click(Self::act(cx, Self::turn_antenna_as_typed)),
            );
        let flat = self.option(rotor::AXES) != rotor::BOTH;
        let lines = LINES.into_iter().filter(|l| !flat || l[0].1 != "5° up");
        let deeds = lines.flatten().map(|(name, label)| {
            let run = rotor::DEEDS.iter().find(|d| d.0 == name);
            let run = run.expect("each of these is there").2;
            chip(name, label, false)
                .h(px(tight(44.0)))
                .on_click(Self::act(cx, run))
        });
        let deeds: Vec<_> = deeds.collect();
        column()
            .gap(px(tight(8.0)))
            .child(head)
            .children(place)
            .child(words)
            .child(typed)
            .child(columns(2, deeds))
            .child(
                column()
                    .child(self.switch_row("Follow the satellite", rotor::FOLLOW, cx))
                    .child(self.switch_row(rotor::PARK_AFTER, rotor::PARK_AFTER, cx))
                    .child(connect),
            )
            .child(settings)
    }

    /// The antenna beside the waterfall of the Listen screen: where it points, and the few things that are done while
    /// listening. The map, the countries and the setup are a page of their own.
    pub(super) fn antenna_part(&self, alone: bool, cx: &mut Context<Self>) -> Div {
        let on = self.is_on(rotor::SWITCH);
        let head = row()
            .flex_none()
            .gap(px(8.0))
            .whitespace_nowrap()
            .child(headline("Antenna"))
            .child(div().flex_1())
            .child(
                chip("antenna page", format!("Map and setup {MORE}"), false)
                    .on_click(Self::act(cx, |s| s.show(Screen::Rotator))),
            );
        let part = card().flex_none().gap(px(tight(8.0))).child(head);
        let words = dim(self.rotator_words()).whitespace_normal();
        if !on {
            return part.child(words).child(columns(
                2,
                vec![
                    chip("connect antenna", "Connect", MAIN)
                        .on_click(Self::act(cx, |s| s.toggle(rotor::SWITCH))),
                    chip("set up antenna", crate::set_up::TAB, false)
                        .on_click(Self::act(cx, |s| s.open_settings(rotor::PAGE))),
                ],
            ));
        }
        let place = self.antenna_place().unwrap_or("No direction yet".into());
        let place = bold(place)
            .text_size(px(letters(22.0)))
            .line_height(px(wide(28.0)))
            .text_color(rgb(hue().text_strong));
        let size = sized(190.0, 170.0);
        let dial = alone.then(|| {
            row().flex_none().justify_center().child(
                div()
                    .relative()
                    .flex_none()
                    .size(px(size))
                    .child(self.azimuth_dial("direction beside", cx)),
            )
        });
        let typed = row()
            .gap(px(tight(8.0)))
            .child(
                self.named_field("Turn to", rotor::TURN, rotor::PLACE_EXAMPLE, cx)
                    .flex_1(),
            )
            .child(
                chip("turn there", "Turn", MAIN)
                    .h(px(tight(54.0)))
                    .on_click(Self::act(cx, Self::turn_antenna_as_typed)),
            );
        let kept = self.headings().into_iter().take(6).enumerate();
        let kept: Vec<_> = kept
            .map(|(i, heading)| {
                let name = raw(&heading.name);
                let goal = heading.place;
                chip(("kept beside", i), name.clone(), false)
                    .named(format!("Turn the antenna to {name}"))
                    .on_click(Self::act(cx, move |s| {
                        let done = s.turn_antenna_as(&goal);
                        s.or_say(done);
                    }))
            })
            .collect();
        let deeds = [
            ("Turn left", "10° left"),
            ("Turn right", "10° right"),
            ("Turn to the contact", "To the contact"),
            ("Park the rotator", "Park"),
        ];
        let deeds = deeds.map(|(name, label)| {
            let run = rotor::DEEDS.iter().find(|d| d.0 == name);
            let run = run.expect("each of these is there").2;
            chip(name, label, false).on_click(Self::act(cx, run))
        });
        part.child(place)
            .child(words)
            .children(dial)
            .child(typed)
            .child(self.option_segments(rotor::PATH, cx))
            .children((!kept.is_empty()).then(|| wrap(kept)))
            .child(columns(2, deeds))
            .child(
                self.switch_row("Follow the satellite", rotor::FOLLOW, cx)
                    .border_b_0(),
            )
            .child(
                chip("stop antenna", "Stop", false)
                    .bg(rgb(hue().transmit))
                    .text_color(rgb(0xffffff))
                    .font_weight(BOLD)
                    .on_click(Self::act(cx, |s| {
                        let done = s.stop_all_rotators();
                        s.or_say(done);
                    })),
            )
    }
}
