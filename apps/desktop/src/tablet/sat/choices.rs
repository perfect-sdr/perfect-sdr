// SPDX-License-Identifier: MPL-2.0

//! What the menu "On the map" has beside its first switches: tracks, labels, picture, Google Earth, and which satellites
//! are drawn with their track or have a window of their own.

use gpui::{Context, Div};

use super::*;
use crate::orbit::SATELLITES;
use crate::sat::maps::{AFTER, BEFORE, BODIES, LABELS, PICTURE, PLOTTED, earth};
use crate::sat::{View, together};
use crate::windows::Module;

impl Station {
    pub(in crate::tablet) fn map_choices(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let title = |text: &'static str, key: &'static str, cx: &mut Context<Self>| {
            self.label(text, key, cx)
                .pt(px(tight(12.0)))
                .text_size(px(small()))
                .text_color(rgb(hue().text_dim))
        };
        let looks = column()
            .flex_none()
            .child(self.switch_row("Sun and moon", BODIES, cx))
            .child(self.switch_row("Other stations", together::SHOWN, cx))
            .child(self.option_row(LABELS, LABELS, cx))
            .child(self.option_row("Track before", BEFORE, cx))
            .child(self.option_row("Track after", AFTER, cx))
            .child(self.option_row("Picture", PICTURE, cx))
            .child(
                line()
                    .id("edit stations")
                    .cursor_pointer()
                    .child(div().flex_1().child("Change the other stations"))
                    .child(dim(MORE))
                    .on_click(Self::act(cx, |s| {
                        s.tablet.sheet = None;
                        s.show_sat(View::Together);
                    })),
            );
        let google = (!crate::MOBILE).then(|| {
            column()
                .flex_none()
                .child(title("Google Earth", earth::SWITCH, cx))
                .child(self.switch_row("Keep the file up to date", earth::SWITCH, cx))
                .child(self.switch_row("Camera follows", earth::FOLLOWS, cx))
                .child(self.option_row("Tilt", earth::TILT, cx))
                .child(self.option_row("Looks to", earth::TURN, cx))
                .child(
                    line()
                        .child(
                            dim(self.earth_words())
                                .flex_1()
                                .min_w_0()
                                .whitespace_normal()
                                .text_size(px(small())),
                        )
                        .child(
                            chip("open earth", "Open", false)
                                .flex_none()
                                .named(earth::OPEN)
                                .on_click(Self::act(cx, Self::open_earth)),
                        ),
                )
        });
        let mut all = self.satellites_wanted();
        let (chosen, windows) = (self.plotted_too(), self.satellite_windows());
        for i in chosen.iter().chain(&windows) {
            if !all.contains(i) {
                all.push(*i);
            }
        }
        // Those that are drawn come first, so that they are found again.
        all.sort_by_key(|i| !chosen.contains(i) && *i != self.tracked);
        let rows = all.into_iter().map(|i| {
            let followed = i == self.tracked;
            let drawn = followed || chosen.contains(&i);
            let out = windows.contains(&i);
            let name = SATELLITES[i].name;
            line()
                .id(("on map", i))
                .min_h(px(tight(40.0)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(name)
                        .when(drawn, |d| d.text_color(rgb(hue().text_strong))),
                )
                .when(!crate::MOBILE, |d| {
                    let color = if out {
                        hue().text_strong
                    } else {
                        hue().text_dim
                    };
                    d.child(
                        row()
                            .id(("window", i))
                            .flex_none()
                            .justify_center()
                            .size(px(tight(36.0)))
                            .rounded(px(tight(8.0)))
                            .cursor_pointer()
                            .when(out, |d| d.bg(rgb(hue().button)))
                            .child(icon("own", 16.0, color))
                            .named(format!("{name} in its own window"))
                            .pressed(out)
                            .on_click(Self::act(cx, move |s| match out {
                                true => s.put_back(Module::Satellite(SATELLITES[i].number)),
                                false => s.open_satellite_window(i),
                            })),
                    )
                })
                .child(match followed {
                    true => dim("Followed").flex_none().into_any_element(),
                    false => checkbox(("drawn", i), drawn)
                        .named(name)
                        .on_click(Self::act(cx, move |s| s.plot_or_not(i)))
                        .into_any_element(),
                })
        });
        let rows: Vec<_> = rows.collect();
        let several = column()
            .flex_none()
            .child(title("Satellites with their track", PLOTTED, cx))
            .children(rows);
        [Some(looks), google, Some(several)]
            .into_iter()
            .flatten()
            .collect()
    }
}
