// SPDX-License-Identifier: MPL-2.0

//! The sun and the magnetic field on a phone.

use gpui::{AnyElement, Context, div, px};

use super::Page;
use super::kit::*;
use crate::station::*;
use crate::sun_charts::{ROWS, SPAN};
use crate::theme::*;
use crate::windows::Module;
use crate::words::prelude::*;

impl Station {
    pub fn phone_shows_the_sun(&self) -> bool {
        self.phone.page == Page::AirSpace
    }

    pub fn phone_opens_the_sun(&mut self) {
        self.open_page(Page::AirSpace);
    }

    pub fn phone_shows_the_air_map(&self) -> bool {
        self.phone.page == Page::AirMap
    }

    /// The numbers of now, the last days, and the whole cycle of the sun.
    pub fn air_space(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Magnetic field and sun", None, cx);
        let size = (area.0, 230.0);
        let chart = self.part_page(Module::Magnetic, size, cx);
        let tall = |high: f32, chart: AnyElement| {
            column()
                .flex_none()
                .mx(px(SIDES))
                .h(px(high))
                .child(div().flex_1().min_h_0().child(chart))
                .into_any_element()
        };
        let mut content = vec![
            column()
                .flex_none()
                .h(px(size.1))
                .child(chart)
                .into_any_element(),
        ];
        let facts = self.space_facts().into_iter().chain(self.wind_facts());
        content.extend(facts.map(|(name, value)| self.fact_line(name, "", value, cx)));
        for (name, text) in self.vhf_words() {
            content.push(caption(name).into_any_element());
            content.push(remark(text).into_any_element());
        }

        content.push(caption("X-rays").into_any_element());
        content.push(tall(170.0, self.xray_chart().into_any_element()));
        content.push(remark(self.flare_words()).into_any_element());

        content.push(caption("Sun, 30 days").into_any_element());
        let shown = ROWS.iter().filter(|r| self.is_on(r.1)).count() as f32;
        if shown > 0.0 {
            content.push(tall(
                shown * 70.0 + 20.0,
                self.month_chart().into_any_element(),
            ));
        }
        content.push(remark(self.month_words()).into_any_element());
        content.extend(ROWS.map(|(name, switch)| self.switch_line(name, switch, cx)));

        content.push(caption("Solar cycle").into_any_element());
        content.push(tall(220.0, self.cycle_chart().into_any_element()));
        content.push(remark(self.cycle_words()).into_any_element());
        content.push(self.option_line("Shown", SPAN, cx));
        self.rolls("space weather", title, content, cx)
    }
}
