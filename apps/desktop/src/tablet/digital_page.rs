// SPDX-License-Identifier: MPL-2.0

//! The Digital screen: the modes at the left, in the middle the waterfall with the text and what is sent, at the right the
//! contact and the lists.

use gpui::{Context, div, px};

use super::*;
use crate::borders::Border;
use crate::digital::families::PANE;
use crate::digital::parts::Side;
use crate::digital::{MODE, REVERSED, kit, name_of};
use crate::windows::Module;
use crate::words::prelude::*;

/// Width of the column with the modes.
const MODES: f32 = 204.0;

impl Station {
    pub(super) fn digital_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mode = name_of(self.option(MODE), self.is_on(REVERSED));
        let has_modes = self.is_on(PANE);
        let index = self.selected_on(Screen::Digital);
        let digits =
            (index < self.receivers.len()).then(|| self.digits(index, sized(0.8, 0.72), cx));
        let head = self
            .head(Some("Digital"), cx)
            .child(self.radio_button(cx))
            .child(
                pill("digital mode button", mode, has_modes)
                    .child(dim(DOWN))
                    .named("Modes")
                    .on_click(Self::act(cx, |s| s.toggle(PANE))),
            )
            .children(digits)
            .child(div().flex_1())
            .child(self.view_button(cx));
        let upright = self.is_upright();
        let modes = has_modes.then(|| {
            self.digital_modes_pane(cx)
                .flex_none()
                .w(px(wide(MODES)))
                .h_full()
        });
        let places = kit::flowing("digital places")
            .gap(px(tight(6.0)))
            .children(self.digital_places(cx))
            .children(self.info("Usual frequencies", cx));
        let water = self.digital_water_card(cx);
        let text = (!self.is_out(Module::DigitalText)).then(|| self.digital_text_part(cx));
        let send = self.digital_send_part(cx);
        let middle = column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(tight(8.0)))
            .child(places)
            .child(water)
            .children(text)
            .child(send);
        let side = self.digital_side(cx);
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)));
        let body = match upright {
            true => body
                .flex_col()
                .gap(px(tight(10.0)))
                .child(
                    row()
                        .items_stretch()
                        .flex_1()
                        .min_h_0()
                        .gap(px(tight(10.0)))
                        .children(modes)
                        .child(middle),
                )
                .child(side.flex_row().h(px(330.0))),
            false => body
                .children(modes.map(|m| m.mr(px(tight(10.0)))))
                .child(middle)
                .child(self.border(Border::Part(Part::Messages), cx))
                .child(side.flex_none().w(px(self.extent(Part::Messages)))),
        };
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// The contact that is being made, and below it the lists.
    fn digital_side(&self, cx: &mut Context<Self>) -> Div {
        let chosen = Some(self.digital.side);
        let choice = Self::segments(
            "digital side",
            Side::ALL,
            chosen,
            cx,
            Self::show_digital_side,
        );
        let lists = kit::card()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(choice)
            .child(self.digital_side_content(self.digital.side, cx));
        let contact = (!self.is_out(Module::DigitalContact)).then(|| {
            let part = self.digital_contact_part(cx);
            match self.is_upright() {
                true => part.flex_1().min_w_0(),
                false => part,
            }
        });
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .gap(px(tight(8.0)))
            .children(contact)
            .child(lists)
    }
}
