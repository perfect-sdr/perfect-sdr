// SPDX-License-Identifier: MPL-2.0

//! The band maps beside each other on the DX spots screen, and what is going on above the list.

use gpui::{Context, Div, div, px};

use super::*;
use crate::cluster::console::VIEW;
use crate::cluster::maps::{BESIDE, MAPS, OWN};
use crate::cluster::overview::HEARD;
use crate::windows::Module;

/// Width of a band map.
const WIDTH: f32 = 230.0;
/// What the menu and the list of spots need beside the maps, and the card with the sources.
const MENU: f32 = 190.0;
const LIST: f32 = 330.0;
const SOURCES: f32 = 322.0;

impl Station {
    /// How many band maps stand beside each other: as many as chosen, if there is room.
    pub fn maps_side_by_side(&self) -> usize {
        let chosen = self.option(BESIDE).parse().unwrap_or(1);
        // Upright, the sources are below.
        let sources = if self.is_upright() { 0.0 } else { SOURCES };
        let room = self.window.0 - wide(MENU + LIST + sources);
        let fitting = (room / (wide(WIDTH) + tight(10.0))) as usize;
        fitting.clamp(1, chosen)
    }

    pub(super) fn spot_maps(&self, cx: &mut Context<Self>) -> Div {
        let shown = self.maps_here(self.maps_side_by_side());
        let width = |maps: usize| {
            let maps = maps.max(1) as f32;
            wide(WIDTH) * maps + tight(10.0) * (maps - 1.0)
        };
        let tabs = row()
            .flex_none()
            .flex_wrap()
            .gap(px(5.0))
            .children(self.map_tabs(&shown, cx));
        let count = self.band_maps().len();
        let away = shown.is_empty().then(|| {
            let all = (0..count).map(Module::BandMap).collect();
            card().flex_1().child(self.away(all, cx))
        });
        let cards = shown.iter().map(|map| {
            card()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .p(px(tight(10.0)))
                .child(self.band_map(*map, cx))
        });
        column()
            .flex_none()
            .min_h_0()
            .w(px(width(shown.len())))
            .gap(px(tight(8.0)))
            .child(tabs)
            .child(
                row()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .gap(px(tight(10.0)))
                    .children(cards)
                    .children(away),
            )
    }

    /// Where the action is, and the choice of what is shown below it.
    pub(super) fn spots_overview(&self, cx: &mut Context<Self>) -> Div {
        column()
            .flex_none()
            .gap(px(tight(8.0)))
            .children(self.news_line(cx).map(|d| d.px(px(tight(6.0)))))
            .child(
                card()
                    .flex_none()
                    .py(px(tight(8.0)))
                    .gap(px(tight(4.0)))
                    .child(
                        self.label("Where the action is", "Where the action is", cx)
                            .text_size(px(small()))
                            .text_color(rgb(hue().text_dim)),
                    )
                    .child(self.action_bars(sized(64.0, 50.0), cx)),
            )
            .child(row().child(self.option_segments(VIEW, cx)))
    }

    /// The lines for all this in the card with the sources and filters.
    pub(super) fn map_controls(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.label("Band maps", MAPS, cx)
                .flex_none()
                .pt(px(tight(4.0)))
                .text_size(px(small()))
                .text_color(rgb(hue().text_dim))
                .into_any_element(),
            self.option_row("Side by side", BESIDE, cx)
                .into_any_element(),
            self.switch_row("My contacts", OWN, cx).into_any_element(),
            div()
                .flex_none()
                .child(self.switch_row(HEARD, HEARD, cx))
                .into_any_element(),
        ]
    }
}
