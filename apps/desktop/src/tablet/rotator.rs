// SPDX-License-Identifier: MPL-2.0

//! The menu of the antenna rotator, above the Satellites and the Listen screen. What it does is in [`crate::rotor`].

use gpui::{Context, Div, Stateful, px};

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
        self.is_on(rotor::SWITCH).then(|| {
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
}
