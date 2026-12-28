// SPDX-License-Identifier: MPL-2.0

//! What a transceiver does while a satellite passes: what it is told now, where each frequency goes, corrections,
//! converters, and its own controls. How it works is in `crate::sat::tuning` and `crate::transceiver::satellite`.

use gpui::{Context, Div, div, px};

use super::*;
use crate::choice::At;
use crate::orbit::SATELLITES;
use crate::sat::tuning::{
    CONVERTERS, DOWNLINK, EVERY, FROM, LINK, MODES, OFFSET, SATELLITE_MODE, SIDE, STEP, TO, TONES,
    USED_BY, WHILE_SENDING,
};
use crate::transceiver::beside::UPLINK;
use crate::transceiver::{self, second, send};
use crate::words::prelude::*;

/// Two parts stand beside each other if each can be this wide.
const PART: f32 = 360.0;

/// Steps in Hz, with what the buttons say.
const MOVES: [(f64, &str); 4] = [
    (-1000.0, "\u{2212}1 kHz"),
    (-100.0, "\u{2212}100 Hz"),
    (100.0, "+100 Hz"),
    (1000.0, "+1 kHz"),
];
const CORRECTS: [(f64, &str); 4] = [
    (-100.0, "\u{2212}100"),
    (-10.0, "\u{2212}10"),
    (10.0, "+10"),
    (100.0, "+100"),
];

/// How each connection field of the second radio is called, and what is in it while it is empty.
const FIELDS: [(&str, &str, &str); 5] = [
    (second::PORT, "Port", "/dev/ttyUSB1"),
    (second::ADDRESS, "Address", "localhost:4534"),
    (second::USER, "User", ""),
    (second::PASSWORD, "Password", ""),
    (second::CIV, "CI-V address", "By itself"),
];

/// Text over as many lines as it needs.
fn words(text: impl Into<SharedString>) -> Div {
    div().w_full().whitespace_normal().child(text.into())
}

impl Station {
    pub(super) fn sat_radio(&mut self, cx: &mut Context<Self>) -> Div {
        let one = [
            self.radio_now_card(cx),
            self.listens_card(cx),
            self.links_card(cx),
        ];
        let other = [
            self.corrections_card(cx),
            self.converters_card(cx),
            self.second_radio_card(cx),
            self.radio_controls_card(cx),
        ];
        let side = || {
            column()
                .flex_1()
                .flex_basis(px(PART))
                .min_w(px(PART.min(self.window.0 - 40.0)))
                .gap(px(tight(8.0)))
        };
        let list = div()
            .id("satellite radio")
            .flex_1()
            .min_h_0()
            .pr(px(10.0))
            .overflow_y_scroll()
            .child(
                row()
                    .flex_wrap()
                    .items_start()
                    .gap(px(tight(8.0)))
                    .child(side().children(one))
                    .child(side().children(other)),
            );
        column().child(self.scrolls("satellite radio", list, cx))
    }

    /// A part with its name, and what explains it.
    fn radio_part(&self, name: &'static str, key: &'static str, cx: &mut Context<Self>) -> Div {
        card().flex_none().child(
            row()
                .gap(px(6.0))
                .child(headline(name))
                .children(self.info(key, cx)),
        )
    }

    fn radio_now_card(&self, cx: &mut Context<Self>) -> Div {
        let now = self.radio_words();
        let now = now.unwrap_or("No transceiver has anything to do with the satellite yet".into());
        let link = self.seen_at(At::On(Screen::Satellites), Self::sat_link);
        let tone = link.and_then(|l| l.channel).map(|c| c.arm);
        let arm = tone.filter(|t| *t > 0.0).map(|_| {
            let name = match self.is_arming() {
                true => "Arming",
                false => "Arm",
            };
            chip("arm", name, self.is_arming()).on_click(Self::act(cx, |s| {
                let done = s.arm_satellite();
                s.or_say(done);
            }))
        });
        let about = arm.is_some().then(|| {
            dim("This satellite sleeps until it hears a tone for two seconds. Arm sends it.")
                .whitespace_normal()
        });
        let suggest = chip("suggest", "Suggest for this radio", false)
            .on_click(Self::act(cx, Self::suggest_ways));
        let settings = chip("connection", format!("Connection {MORE}"), false)
            .on_click(Self::act(cx, |s| s.open_settings(transceiver::SWITCH)));
        self.radio_part("Radio now", "Radio now", cx)
            .child(words(now).text_color(rgb(hue().text_strong)))
            .children(about)
            .child(wrap(arm.into_iter().chain([suggest, settings])))
    }

    /// Which signal it is about, and how to move inside of it.
    fn listens_card(&self, cx: &mut Context<Self>) -> Div {
        let satellite = &SATELLITES[self.tracked];
        let part = self.radio_part("Listening to", "Move the receive frequency", cx);
        if satellite.channels.is_empty() {
            return part.child(dim("Nothing is known that it sends"));
        }
        let link = self.seen_at(At::On(Screen::Satellites), Self::sat_link);
        let here = link.and_then(|l| satellite.channel_at(l.sky / 1e6));
        let channels = satellite.channels.iter().enumerate().map(|(i, c)| {
            chip(("signal", i), c.name, here == Some(i)).on_click(Self::act(cx, move |s| {
                s.at(At::On(Screen::Satellites), |s| s.go_to_channel(i))
            }))
        });
        let channels: Vec<_> = channels.collect();
        let place = match link {
            Some(link) => format!(
                "{} sends on {:.4} MHz {}",
                satellite.name,
                link.sky / 1e6,
                link.down_mode.label()
            ),
            None => "The receiver is on another frequency".into(),
        };
        let moves = MOVES.map(|(by, name)| {
            chip(name, name, false).on_click(Self::act(cx, move |s| {
                s.at(At::On(Screen::Satellites), |s| s.move_downlink(by))
            }))
        });
        let log = self.talks_by_radio().map(|_| {
            wrap([chip("log", "Log contact", false).on_click(Self::act(cx, Self::start_contact))])
        });
        part.child(wrap(channels))
            .child(dim(place).whitespace_normal())
            .children(link.map(|_| columns(4, moves)))
            .children(log)
    }

    fn links_card(&self, cx: &mut Context<Self>) -> Div {
        let rows = column()
            .child(self.option_row("Receive frequency", DOWNLINK, cx))
            .child(self.option_row("Send frequency", UPLINK, cx))
            .child(self.switch_row("Satellite mode", SATELLITE_MODE, cx))
            .child(self.switch_row("Set the modes", MODES, cx))
            .child(self.switch_row("Set the tone", TONES, cx))
            .child(self.option_row("Smallest step", STEP, cx))
            .child(self.option_row("How often", EVERY, cx))
            .child(
                self.option_row("Doppler while sending", WHILE_SENDING, cx)
                    .border_b_0(),
            );
        self.radio_part("Where the frequencies go", "Radio and satellite", cx)
            .child(rows)
    }

    fn corrections_card(&self, cx: &mut Context<Self>) -> Div {
        let name = SATELLITES[self.tracked].name;
        let ways = [
            (true, "Send", "Send correction"),
            (false, "Receive", "Receive correction"),
        ];
        let ways = ways.map(|(up, label, key)| {
            let hz = self.link_correction(up);
            let mut step = |by: f64, label: &'static str| {
                chip(label, label, false)
                    .named(format!("{key} {label} Hz"))
                    .on_click(Self::act(cx, move |s| s.correct_link(up, by)))
            };
            let [a, b, c, d] = CORRECTS;
            let steps = [a, b, c, d].map(|(by, label)| step(by, label));
            let none = (hz != 0.0).then(|| {
                chip("none", "Back to 0", false)
                    .on_click(Self::act(cx, move |s| s.set_link_correction(up, 0.0)))
            });
            column()
                .id(key)
                .flex_none()
                .gap(px(tight(6.0)))
                .child(
                    row()
                        .min_h(px(tight(38.0)))
                        .child(self.label(label, key, cx).flex_1())
                        .children(none)
                        .child(
                            div()
                                .flex_none()
                                .pl(px(10.0))
                                .child(minus(format!("{hz:+.0} Hz"))),
                        ),
                )
                .child(columns(4, steps))
        });
        self.radio_part("Corrections", "Send correction", cx)
            .child(
                dim(format!(
                    "Only for {name}. Speak, and move the send frequency until your own voice sounds right."
                ))
                .whitespace_normal(),
            )
            .children(ways)
    }

    fn converters_card(&self, cx: &mut Context<Self>) -> Div {
        let all = self.converters();
        let lines = all.iter().enumerate().map(|(i, converter)| {
            let (name, about) = converter.words();
            line()
                .id(("converter", i))
                .child(two_lines(name, about))
                .child(
                    chip("remove", "Remove", false).on_click(Self::act(cx, move |s| {
                        let done = s.remove_converter(i);
                        s.or_say(done);
                    })),
                )
        });
        let lines: Vec<_> = lines.collect();
        let field =
            |label, name, empty, cx: &mut Context<Self>| self.named_field(label, name, empty, cx);
        let typed = [
            field("From, MHz", FROM, "2400", cx),
            field("To, MHz", TO, "2450", cx),
            field("Offset, MHz", OFFSET, "1968", cx),
        ];
        self.radio_part("Converters", CONVERTERS, cx)
            .child(
                dim("For a transverter, or a converter at the antenna. QO-100 has its own under Settings, Satellites.")
                    .whitespace_normal(),
            )
            .children(lines)
            .child(columns(3, typed))
            .child(
                column()
                    .child(self.option_row("For", LINK, cx))
                    .child(self.option_row("The radio is", SIDE, cx))
                    .child(self.option_row("Used by", USED_BY, cx).border_b_0()),
            )
            .child(wrap([chip("add converter", "Add converter", false)
                .on_click(Self::act(cx, Self::add_typed_converter))]))
    }

    fn second_radio_card(&self, cx: &mut Context<Self>) -> Div {
        let part = self.radio_part("Second radio", second::SWITCH, cx).child(
            self.switch_row(second::SWITCH, second::SWITCH, cx)
                .border_b_0(),
        );
        if !self.is_on(second::SWITCH) {
            return part;
        }
        let way = self.option(second::WAY);
        let wanted = second::fields(way);
        let fields = FIELDS.into_iter().filter(|f| wanted.contains(&f.0));
        let fields: Vec<_> = fields
            .map(|(name, label, empty)| self.named_field(label, name, empty, cx))
            .collect();
        let serial = wanted.contains(&second::CIV);
        let cable = wanted.contains(&second::PORT);
        let keyed = self.sat.tuning.second.status.keyed;
        let key = self.can_key_second().is_ok().then(|| {
            chip("key second", if keyed { "Stop" } else { "Transmit" }, keyed).on_click(Self::act(
                cx,
                move |s| {
                    let done = s.key_second(!keyed);
                    s.or_say(done);
                },
            ))
        });
        part.child(words(self.second_words()))
            .children(key.map(|k| wrap([k])))
            .child(
                column()
                    .child(self.option_row("Connection", second::WAY, cx).border_b_0())
                    .when(serial, |d| {
                        d.child(self.option_row("Model", second::MODEL, cx).border_b_0())
                    })
                    .when(cable, |d| {
                        d.child(self.option_row("Speed", second::SPEED, cx).border_b_0())
                    }),
            )
            .children(fields)
    }

    /// The transceiver itself, as in its own menu.
    fn radio_controls_card(&self, cx: &mut Context<Self>) -> Div {
        let part = self
            .radio_part("Transceiver", transceiver::SWITCH, cx)
            .child(
                self.switch_row("Connect transceiver", transceiver::SWITCH, cx)
                    .border_b_0(),
            );
        if !self.is_on(transceiver::SWITCH) {
            return part;
        }
        part.child(self.transceiver_display().w_full())
            .child(
                self.switch_row(send::ALLOWED, send::ALLOWED, cx)
                    .border_b_0(),
            )
            .children(self.transceiver_controls(cx))
    }
}
