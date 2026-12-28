// SPDX-License-Identifier: MPL-2.0

//! The beacons on a phone: who sends now, and all of them with what was heard.

use gpui::{AnyElement, Context, px};
use perfect_sdr_propagation::beacons::{self, BEACONS, FREQUENCIES, LONE};
use perfect_sdr_propagation::reports::BANDS;

use super::kit::*;
use crate::beacon_watch::{LONE_PAGE, NOTICE, PAGE, heard_words};
use crate::station::*;
use crate::theme::*;
use crate::units;
use crate::words::{prelude::*, raw};
use crate::wspr_own::ASK;

/// So many reports are listed.
const LISTED: usize = 30;

impl Station {
    pub fn air_beacons(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let time = now();
        let title = self.small_title("Beacons", None, cx);
        let next = beacons::remaining(time).ceil();
        let mut content = vec![
            remark(format!(
                "Eighteen stations around the world send one after the other. The next one begins in {next:.0} s."
            ))
            .into_any_element(),
        ];
        if let Some(i) = self.air.beacons.following() {
            content.push(
                entry("stop following")
                    .child(two_lines(
                        format!("Following {}", BEACONS[i].call),
                        "The band changes every ten seconds",
                    ))
                    .child(
                        chip("stop", "Stop", MAIN)
                            .on_click(Self::act(cx, Self::stop_following_beacon)),
                    )
                    .into_any_element(),
            );
        }
        content.extend((0..FREQUENCIES.len()).map(|i| self.beacon_line(i, cx)));
        content.extend(self.which_receiver(cx));
        content.push(self.switch_line(NOTICE, NOTICE, cx));
        content.push(caption("All beacons").into_any_element());
        content.push(
            remark("Each sends its callsign, then four dashes with 100, 10, 1 and 0.1 watts.")
                .into_any_element(),
        );
        content.extend((0..BEACONS.len()).map(|i| self.whole_beacon(i, time, cx)));
        content.push(self.deed_line("Which are on the air", "", cx, |s| {
            s.propagation.open = Some(PAGE);
        }));
        content.push(caption("Other beacons").into_any_element());
        content.extend(LONE.iter().enumerate().map(|(i, b)| {
            entry(("lone beacon", i))
                .child(two_lines(
                    format!("{}, {:.3} MHz", b.call, b.hz / 1e6),
                    b.about,
                ))
                .child(
                    chip(("lone", i), "Listen", false).on_click(Self::act(cx, move |s| {
                        if let Err(e) = s.listen_to_lone(i) {
                            s.say(e);
                        }
                    })),
                )
                .into_any_element()
        }));
        content.push(self.deed_line("About DK0WCY", "", cx, |s| {
            s.propagation.open = Some(LONE_PAGE);
        }));
        content.push(caption("WSPR").into_any_element());
        content.push(self.switch_line(ASK, ASK, cx));
        content.push(remark(self.my_wspr_words()).into_any_element());
        content.extend(self.my_wspr().iter().take(LISTED).map(|own| {
            let call = raw(&own.call).to_string();
            let about = format!(
                "{}, {}",
                units::about(own.km),
                crate::sync::ago(time - own.time)
            );
            entry("wspr")
                .child(two_lines(
                    format!("{call}, {}", BANDS[own.band].name),
                    about,
                ))
                .child(dim(format!("{} dB", own.snr)).flex_none())
                .into_any_element()
        }));
        self.rolls("beacons", title, content, cx)
    }

    /// One beacon, with the band on which it is or comes next.
    fn whole_beacon(&self, i: usize, time: f64, cx: &mut Context<Self>) -> AnyElement {
        let beacon = &BEACONS[i];
        let f = beacons::follows(i, time);
        let wait = beacons::until(i, f, time);
        let when = match wait {
            0.0 => format!("now on {}", FREQUENCIES[f].0),
            _ => format!("{} in {:.0} s", FREQUENCIES[f].0, wait.ceil()),
        };
        let way = self
            .beacon_way(beacon.at())
            .map(|(km, short, _)| format!("{} at {short:.0}°", units::about(km)));
        let last = (0..FREQUENCIES.len())
            .filter_map(|f| Some((f, self.air.beacons.last_heard(i, f, time)?)))
            .max_by(|a, b| a.1.0.time.total_cmp(&b.1.0.time))
            .map(|(f, last)| format!("{}: {}", FREQUENCIES[f].0, heard_words(last, time)));
        let state = match beacon.active {
            true => when,
            false => "silent".into(),
        };
        let about: Vec<String> = last.into_iter().chain([state]).chain(way).collect();
        let followed = self.air.beacons.following() == Some(i);
        entry(("whole beacon", i))
            .when(!beacon.active, |d| d.opacity(0.6))
            .child(two_lines(
                format!("{}, {}", beacon.call, beacon.place),
                about.join(", "),
            ))
            .child(
                chip(("follow beacon", i), "Follow", followed)
                    .px(px(12.0))
                    .on_click(Self::act(cx, move |s| match followed {
                        true => s.stop_following_beacon(),
                        false => {
                            if let Err(e) = s.follow_beacon(i) {
                                s.say(e);
                            }
                        }
                    })),
            )
            .into_any_element()
    }
}
