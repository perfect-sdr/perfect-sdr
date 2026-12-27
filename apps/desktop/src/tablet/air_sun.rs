// SPDX-License-Identifier: MPL-2.0

//! The view Sun of the Propagation screen on a computer and an iPad.

use gpui::{Context, Div};

use super::*;
use crate::windows::Module;

impl Station {
    pub(super) fn sun_view(&mut self, cx: &mut Context<Self>) -> Div {
        let (wide, high) = self.window;
        let facts = self.sun_facts(cx);
        let part = |module: Module, cx: &mut Context<Self>| match self.is_out(module) {
            true => self.away(vec![module], cx),
            false => match module {
                Module::SunChart => self.month_box(cx),
                Module::SolarCycle => self.cycle_box(cx),
                _ => self.magnetic_field(cx),
            },
        };
        let month = part(Module::SunChart, cx);
        let cycle = part(Module::SolarCycle, cx);
        let magnetic = part(Module::Magnetic, cx);
        let xrays = self.xray_box(cx);
        let framed = |d: Div| d.rounded(px(tight(14.0))).overflow_hidden();
        let gap = px(tight(12.0));
        // Side by side if everything has room that way, else one below the other.
        if wide >= 1000.0 && high >= 780.0 {
            let left = column().flex_1().min_w_0().gap(gap);
            let right = column().flex_1().min_w_0().gap(gap);
            return column()
                .min_h_0()
                .min_w_0()
                .gap(gap)
                .child(facts.flex_none())
                .child(
                    row()
                        .items_stretch()
                        .flex_1()
                        .min_h_0()
                        .gap(gap)
                        .child(left.child(framed(month).flex_1()))
                        .child(
                            right
                                .child(framed(xrays).flex_1())
                                .child(framed(magnetic).flex_1())
                                .child(framed(cycle).flex_1()),
                        ),
                );
        }
        let sized = |d: Div, high: f32| framed(d).flex_none().h(px(high));
        let list = column()
            .id("sun")
            .flex_1()
            .min_h_0()
            .gap(gap)
            .overflow_y_scroll()
            .child(facts.flex_none())
            .child(sized(month, 560.0))
            .child(sized(xrays, 250.0))
            .child(sized(magnetic, 230.0))
            .child(sized(cycle, 320.0));
        column()
            .min_h_0()
            .min_w_0()
            .child(self.scrolls("sun", list, cx))
    }

    /// The numbers of now, and what they mean for 6 m and 2 m.
    fn sun_facts(&self, cx: &mut Context<Self>) -> Div {
        let facts = self.space_facts().into_iter().chain(self.wind_facts());
        let facts = facts.map(|(name, value)| {
            column()
                .flex_none()
                .child(dim(name).text_size(px(small())))
                .child(bold(value).text_color(rgb(hue().text_strong)))
        });
        let vhf = self.vhf_words().map(|(name, text)| {
            row()
                .items_start()
                .gap(px(tight(10.0)))
                .child(
                    self.label(name, name, cx)
                        .flex_none()
                        .w(px(wide(110.0)))
                        .text_color(rgb(hue().text_dim)),
                )
                .child(div().flex_1().min_w_0().child(text))
        });
        card()
            .child(
                row()
                    .flex_wrap()
                    .gap_x(px(tight(26.0)))
                    .gap_y(px(tight(8.0)))
                    .children(facts),
            )
            .children(vhf)
    }
}
