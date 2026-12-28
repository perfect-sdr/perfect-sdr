// SPDX-License-Identifier: MPL-2.0

//! The view Beacons of the Propagation screen on a computer and an iPad.

use gpui::{Context, Div, div, px, rgb};
use perfect_sdr_propagation::beacons::{self, BEACONS, FREQUENCIES, LONE};
use perfect_sdr_propagation::reports::BANDS;

use super::*;
use crate::beacon_watch::{LONE_PAGE, NOTICE, PAGE, heard_words};
use crate::units;
use crate::words::prelude::*;
use crate::wspr_own::ASK;

/// So many reports are listed.
const LISTED: usize = 40;

impl Station {
    pub(super) fn beacons_view(&mut self, cx: &mut Context<Self>) -> Div {
        let time = now();
        let next = beacons::remaining(time).ceil();
        let watch = &self.air.beacons;
        let follows = watch.following().map(|i| BEACONS[i].call);
        let head = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(12.0)))
            .child(
                column()
                    .flex_1()
                    .min_w(px(260.0))
                    .child(headline(match follows {
                        Some(call) => format!("Following {call}"),
                        None => format!("The next beacon begins in {next:.0} s"),
                    }))
                    .child(
                        self.label(
                            "Each sends its callsign, then four dashes with 100, 10, 1 and 0.1 watts.",
                            "Dashes",
                            cx,
                        )
                        .text_color(rgb(hue().text_soft)),
                    ),
            )
            .children(follows.map(|_| {
                chip("stop following", "Stop following", MAIN)
                    .on_click(Self::act(cx, Self::stop_following_beacon))
            }))
            .child(
                chip("beacon page", "Which are on the air", false)
                    .on_click(Self::act(cx, |s| s.propagation.open = Some(PAGE))),
            );
        let rows: Vec<_> = (0..BEACONS.len())
            .map(|i| self.beacon_row_of(i, time, cx))
            .collect();
        let content = column()
            .id("beacon list")
            .flex_1()
            .min_h_0()
            .gap(px(tight(10.0)))
            .pr(px(tight(12.0)))
            .overflow_y_scroll()
            .child(head)
            .child(
                column()
                    .flex_none()
                    .child(self.beacon_bands(cx))
                    .children(rows),
            )
            .child(
                column()
                    .flex_none()
                    .child(self.switch_row(NOTICE, NOTICE, cx)),
            )
            .child(self.lone_beacons(cx))
            .child(self.wspr_list(cx));
        card()
            .flex_1()
            .min_h_0()
            .child(self.scrolls("beacon list", content, cx))
    }

    /// The names of the columns. Pressing a band tunes to it.
    fn beacon_bands(&self, cx: &mut Context<Self>) -> Div {
        let bands: Vec<_> = FREQUENCIES
            .iter()
            .enumerate()
            .map(|(i, (band, hz))| {
                let listening = self
                    .receiver()
                    .is_some_and(|r| (self.on_air(r) - hz).abs() < 1.0);
                let button = chip(*band, *band, listening)
                    .w_full()
                    .px(px(2.0))
                    .h(px(tight(32.0)))
                    .when(!self.reaches(*hz), |d| d.opacity(0.45))
                    .on_click(Self::act(cx, move |s| match s.listen_to_beacons(i) {
                        Ok(()) => s.say(format!("Listening to the beacons on {band}")),
                        Err(e) => s.say(e),
                    }));
                div().flex_1().min_w_0().child(button)
            })
            .collect();
        self.beacon_line_of(
            dim("Beacon"),
            dim("Distance"),
            dim("Direction"),
            bands,
            Vec::new(),
        )
        .text_size(px(small()))
    }

    fn beacon_line_of(
        &self,
        name: Div,
        far: Div,
        way: Div,
        bands: Vec<Div>,
        deeds: Vec<Stateful<Div>>,
    ) -> Div {
        line()
            .min_h(px(tight(46.0)))
            .py(px(tight(3.0)))
            .gap(px(tight(8.0)))
            .child(name.flex_none().w(px(wide(150.0))))
            .child(far.flex_none().w(px(wide(76.0))).whitespace_nowrap())
            .child(way.flex_none().w(px(wide(84.0))).whitespace_nowrap())
            .children(bands)
            .child(
                row()
                    .flex_none()
                    .w(px(wide(if self.is_on(crate::rotor::SWITCH) {
                        160.0
                    } else {
                        84.0
                    })))
                    .justify_end()
                    .gap(px(tight(6.0)))
                    .children(deeds),
            )
    }

    fn beacon_row_of(&self, i: usize, time: f64, cx: &mut Context<Self>) -> Div {
        let beacon = &BEACONS[i];
        let way = self.beacon_way(beacon.at());
        let place = match beacon.active {
            true => beacon.place.to_string(),
            false => format!("{}, silent", beacon.place),
        };
        let name = two_lines(beacon.call, place).when(!beacon.active, |d| d.opacity(0.6));
        let bands = (0..FREQUENCIES.len()).map(|f| {
            let wait = beacons::until(i, f, time);
            let sends = wait == 0.0 && beacon.active;
            let last = self.air.beacons.last_heard(i, f, time);
            column()
                .flex_1()
                .min_w_0()
                .items_center()
                .rounded(px(6.0))
                .when(sends, |d| d.bg(rgb(hue().selected)))
                .child(
                    div()
                        .text_color(rgb(match (sends, beacon.active) {
                            (true, _) => hue().selected_text,
                            (_, true) => hue().text,
                            _ => hue().text_faint,
                        }))
                        .child(match wait {
                            0.0 => "Now".to_string(),
                            _ => format!("{:.0} s", wait.ceil()),
                        }),
                )
                .children(last.map(|last| {
                    div()
                        .max_w_full()
                        .truncate()
                        .text_size(px(letters(12.0)))
                        .line_height(px(wide(15.0)))
                        .text_color(rgb(match sends {
                            true => hue().selected_text,
                            false => hue().wanted,
                        }))
                        .child(heard_words(last, time))
                }))
        });
        let followed = self.air.beacons.following() == Some(i);
        let small_chip = |d: Stateful<Div>| {
            d.h(px(tight(34.0)))
                .px(px(tight(9.0)))
                .text_size(px(small()))
        };
        let mut deeds = Vec::new();
        if self.is_on(crate::rotor::SWITCH) {
            deeds.push(
                small_chip(chip(("turn beacon", i), "Turn", false))
                    .on_click(Self::act(cx, move |s| {
                        s.turn_to_point(BEACONS[i].at(), false)
                    })),
            );
        }
        deeds.push(
            small_chip(chip(("follow beacon", i), "Follow", followed)).on_click(Self::act(
                cx,
                move |s| match followed {
                    true => s.stop_following_beacon(),
                    false => {
                        if let Err(e) = s.follow_beacon(i) {
                            s.say(e);
                        }
                    }
                },
            )),
        );
        let far = way.map_or(String::new(), |w| units::about(w.0));
        let direction = way.map_or(String::new(), |w| format!("{:.0}° / {:.0}°", w.1, w.2));
        self.beacon_line_of(name, dim(far), dim(direction), bands.collect(), deeds)
    }

    /// Beacons that send all the time.
    fn lone_beacons(&self, cx: &mut Context<Self>) -> Div {
        let rows: Vec<_> = LONE
            .iter()
            .enumerate()
            .map(|(i, b)| {
                line()
                    .child(two_lines(
                        format!("{}, {:.3} MHz", b.call, b.hz / 1e6),
                        b.about,
                    ))
                    .child(
                        chip(("lone beacon", i), "Listen", false)
                            .when(!self.reaches(b.hz), |d| d.opacity(0.45))
                            .on_click(Self::act(cx, move |s| {
                                if let Err(e) = s.listen_to_lone(i) {
                                    s.say(e);
                                }
                            })),
                    )
            })
            .collect();
        column()
            .flex_none()
            .child(
                row()
                    .child(self.label("Other beacons", "Other beacons", cx).flex_1())
                    .child(
                        chip("lone page", "Web page", false)
                            .on_click(Self::act(cx, |s| s.propagation.open = Some(LONE_PAGE))),
                    ),
            )
            .children(rows)
    }

    /// Who heard the user.
    fn wspr_list(&self, cx: &mut Context<Self>) -> Div {
        let time = now();
        let rows = self.my_wspr().iter().take(LISTED).map(|own| {
            let call = raw(&own.call).to_string();
            line()
                .min_h(px(tight(34.0)))
                .whitespace_nowrap()
                .child(dim(crate::sync::ago(time - own.time)).w(px(wide(110.0))))
                .child(bold(BANDS[own.band].name).w(px(wide(60.0))))
                .child(div().flex_1().min_w_0().truncate().child(call))
                .child(div().w(px(wide(90.0))).child(units::about(own.km)))
                .child(div().w(px(wide(70.0))).child(format!("{} dB", own.snr)))
        });
        column()
            .flex_none()
            .child(self.switch_row(ASK, ASK, cx))
            .child(dim(self.my_wspr_words()).py(px(tight(6.0))))
            .children(rows)
    }
}
