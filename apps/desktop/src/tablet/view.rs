// SPDX-License-Identifier: MPL-2.0

//! What stands below View on every screen with a waterfall: how it is drawn, from the colors to the scale.

use gpui::{AnyElement, Context, Div, Stateful};

use super::*;
use crate::dialogs::Item;
use crate::screen::khz;
use crate::waterfall;

impl Station {
    /// Opens [`Sheet::View`] on the screens beside Listen.
    pub(super) fn view_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.tablet.sheet == Some(Sheet::View);
        let button = match desk() {
            true => pill("view", format!("View {DOWN}"), on),
            false => round("view", "color", on),
        };
        self.sheet_button("view", Sheet::View, button, cx)
    }

    /// Everything about the waterfall that is not only for the Listen screen.
    pub(super) fn waterfall_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        // The lines of FT8 come from the slots, at their own pace.
        let speed = self.screen != Screen::Ft8;
        let mut rows = Vec::new();
        for (name, item) in waterfall::items(speed) {
            match item {
                Item::Options => rows.push(self.option_row(name, name, cx).into_any_element()),
                item => rows.extend(self.setting_rows(vec![(name, item)], cx)),
            }
        }
        let edit = line()
            .id("own colors")
            .cursor_pointer()
            .border_b_0()
            .child(div().flex_1().child("Make your own colors"))
            .child(dim(MORE))
            .on_click(Self::act(cx, |s| s.open_settings(waterfall::PAGE)));
        rows.push(edit.into_any_element());
        rows
    }

    /// The sheet of a screen that has one waterfall and no layouts.
    pub(super) fn view_other(&self, cx: &mut Context<Self>) -> Div {
        let mut switches = vec!["Peak hold", "Level scale"];
        if self.screen != Screen::Ft8 {
            switches.extend(["Signal names", "Band plan", "Persistence", "3D view"]);
        }
        let switches = switches
            .into_iter()
            .map(|name| self.switch_row(name, name, cx));
        let switches: Vec<_> = switches.collect();
        let [floor, contrast] = self.color_words();
        let zooms = self.screen != Screen::Ft8;
        let zoom = self.current().filter(|_| zooms);
        column()
            .child(self.sheet_head("Spectrum and waterfall", cx))
            .children(zoom.map(|r| self.slide_row("Zoom", Slider::Zoom, khz(r.span), cx)))
            .child(self.slide_row("Floor", Slider::Floor, floor, cx))
            .child(self.slide_row("Contrast", Slider::Contrast, contrast, cx))
            .child(
                column()
                    .child(self.option_row("Signal", "Signal display", cx))
                    .child(self.option_row("Colors", "Colors", cx))
                    .children(switches)
                    .children(self.clock_rows(cx))
                    .children(self.waterfall_rows(cx)),
            )
    }

    /// FT8 needs the right time.
    fn clock_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        match self.screen {
            Screen::Ft8 => self.setting_rows(crate::clock_check::comparing(), cx),
            _ => Vec::new(),
        }
    }

    /// The darkest level and the distance to the brightest one.
    fn color_words(&self) -> [String; 2] {
        let radio = self.current();
        let unit = match radio.is_some_and(Radio::is_sample) {
            true => "dBm",
            false => "dB",
        };
        let set = (self.value(Slider::Floor), self.value(Slider::Contrast));
        let ft8 = self.ft8.scope.borrow();
        let (floor, contrast) = match radio {
            _ if self.screen == Screen::Ft8 => ft8.colors(set.0, set.1),
            Some(radio) => radio.scope.borrow().colors(set.0, set.1),
            None => (0.0, 0.0),
        };
        let floor = format!("{floor:.0} {unit}").replace('-', "\u{2212}");
        [floor, format!("{contrast:.0} dB")]
    }
}
