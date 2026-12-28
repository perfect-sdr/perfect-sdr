// SPDX-License-Identifier: MPL-2.0

use gpui::{Context, Div, div, px, rgb};

use super::*;
use crate::orbit::SATELLITES;
use crate::sat::sources::ELEMENTS;
use crate::words::prelude::*;
use crate::words::raw;

/// Radius of the earth and its pull, in km and seconds, to tell heights from the time of one turn.
const EARTH: f64 = 6378.137;
const PULL: f64 = 398_600.441_8;

/// The lowest and the highest height of an orbit in km, from its turns per day.
fn heights(motion: f64, eccentricity: f64) -> [f64; 2] {
    let speed = motion * std::f64::consts::TAU / 86_400.0;
    let half = (PULL / (speed * speed)).cbrt();
    [
        half * (1.0 - eccentricity) - EARTH,
        half * (1.0 + eccentricity) - EARTH,
    ]
}

impl Station {
    /// The orbital elements of a satellite, how old they are and where they come from.
    pub(crate) fn sat_elements(&self, satellite: usize, cx: &mut Context<Self>) -> Div {
        let head = row().flex_none().gap(px(8.0)).child(
            self.label(ELEMENTS, ELEMENTS, cx)
                .font_weight(BOLD)
                .flex_1(),
        );
        let Some((element, kepler)) = self.elements(satellite) else {
            let note = match SATELLITES[satellite].is_body() {
                true => "Its place is calculated, it needs no orbit data.",
                false => "There is no orbit data yet.",
            };
            return column()
                .gap(px(6.0))
                .child(head)
                .child(dim(note).whitespace_normal());
        };
        let copy = chip("copy elements", "Copy", false)
            .on_click(Self::act(cx, move |s| s.copy_elements(satellite)));
        let [low, high] = heights(kepler.motion, kepler.eccentricity);
        let epoch = format!(
            "{} {} {}",
            self.sat_date(element.epoch),
            self.sat_second(element.epoch),
            self.sat_zone()
        );
        let facts: Vec<(&'static str, String)> = vec![
            ("Catalog number", element.number.to_string()),
            ("Epoch", epoch),
            ("Age", self.orbit_age_words(satellite)),
            ("Inclination", format!("{:.4}°", kepler.inclination)),
            ("Ascending node", format!("{:.4}°", kepler.node)),
            ("Eccentricity", format!("{:.7}", kepler.eccentricity)),
            ("Argument of perigee", format!("{:.4}°", kepler.perigee)),
            ("Mean anomaly", format!("{:.4}°", kepler.anomaly)),
            ("Turns per day", format!("{:.8}", kepler.motion)),
            ("Change of that", format!("{:.8}", kepler.change)),
            ("Drag (B*)", format!("{:.4e}", kepler.drag)),
            (
                "Time of one turn",
                format!("{:.1} min", 1440.0 / kepler.motion),
            ),
            (
                "Lowest, highest point",
                format!("{}, {}", self.sat_far(low), self.sat_far(high)),
            ),
            ("From", self.orbit_source(satellite)),
            ("Loaded", self.orbit_time(element.time)),
        ];
        let facts = facts.into_iter().map(|(name, value)| {
            row()
                .flex_grow(1.0)
                .flex_basis(px(wide(270.0)))
                .min_h(px(tight(30.0)))
                .gap(px(10.0))
                .border_b_1()
                .border_color(rgb(hue().line))
                .child(dim(name).flex_1())
                .child(div().min_w_0().truncate().child(value))
        });
        // A table has long lines without a space, so each cell may stand on a line of its own.
        let lines = element.text.lines().map(|line| {
            div()
                .w_full()
                .whitespace_normal()
                .child(raw(line.replace(',', ", ").trim_end()))
        });
        let lines = column()
            .p(px(8.0))
            .rounded(px(8.0))
            .bg(rgb(hue().well))
            .font_family(crate::theme::theme().numbers.clone())
            .text_size(px(small()))
            .text_color(rgb(hue().text_soft))
            .children(lines);
        column()
            .gap(px(6.0))
            .child(head.child(copy))
            .children(self.orbit_warning(satellite).map(|w| {
                bold(w)
                    .whitespace_normal()
                    .text_color(rgb(hue().text_strong))
            }))
            .child(div().flex().flex_wrap().gap_x(px(24.0)).children(facts))
            .child(lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heights_fit_to_the_time_of_one_turn() {
        let [low, high] = heights(15.5, 0.0007);
        assert!(
            (400.0..425.0).contains(&low) && high - low < 12.0,
            "{low} {high}"
        );
        let [low, _] = heights(1.0027, 0.0);
        assert!((low - 35_786.0).abs() < 15.0, "{low}");
    }
}
