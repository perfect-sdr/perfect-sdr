// SPDX-License-Identifier: MPL-2.0

//! The Digital screen of a phone: the same parts as on a computer, on pages.

use gpui::{Context, div, px, rgb};

use super::kit::*;
use super::*;
use crate::digital::parts::Page as Part;
use crate::digital::{MODE, REVERSED, name_of};

impl Station {
    pub(super) fn digital_phone(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let page = self.digital.page;
        let chips = Part::ALL.map(|(part, label)| {
            chip(format!("digital page {label}"), label, page == part)
                .on_click(Self::act(cx, move |s| s.show_digital_page(part)))
        });
        let title = column()
            .flex_none()
            .child(self.small_title(name_of(self.option(MODE), self.is_on(REVERSED)), None, cx))
            .child(strip("digital pages", chips));
        let content = match page {
            Part::Text => return self.digital_text_page(area, title, cx),
            Part::Modes => {
                let mut lines: Vec<_> = self
                    .digital_modes_list(cx)
                    .into_iter()
                    .map(|l| l.px(px(12.0)).into_any_element())
                    .collect();
                let places = strip("digital places", self.digital_places(cx));
                lines.insert(0, places.into_any_element());
                lines.insert(
                    0,
                    self.digital_mode_switches(cx)
                        .px(px(12.0))
                        .into_any_element(),
                );
                return self.rolls("digital modes", title, lines, cx);
            }
            Part::Meters => {
                let mut lines = vec![crate::digital::kit::card().child(self.digital_meters(cx))];
                lines.extend(self.again_box(cx).map(|b| b.mx(px(12.0)).mt(px(8.0))));
                let buttons = self.digital_text_buttons(cx).px(px(12.0)).py(px(10.0));
                lines.push(div().child(buttons));
                let lines = lines.into_iter().map(IntoElement::into_any_element);
                return self.rolls("digital meters", title, lines, cx);
            }
            Part::Contact => {
                let contact = self.digital_contact_part(cx).into_any_element();
                return self.rolls("digital contact", title, [contact], cx);
            }
            Part::Side(side) => self.digital_side_content(side, cx),
        };
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(content.px(px(12.0)).pb(px(8.0)))
            .into_any_element()
    }

    /// Waterfall, text and field. Lying down the waterfall is beside the text.
    fn digital_text_page(
        &mut self,
        area: (f32, f32),
        title: Div,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lies = area.0 > area.1;
        let water = div()
            .relative()
            .flex_none()
            .overflow_hidden()
            .bg(rgb(theme().plot))
            .map(|d| match lies {
                true => d.w(px(area.0 * 0.45)).h_full(),
                false => d.w_full().h(px((area.1 * 0.24).max(150.0))),
            })
            .child(self.digital_waterfall(cx));
        // While one types, the keyboard needs the room.
        let tuning = (self.editing.is_none()).then(|| self.digital_tuning(cx));
        let send = self.digital_send_part(cx);
        let text = self.digital_text_part(cx);
        let rest = column().flex_1().min_w_0().min_h_0();
        match lies {
            true => row()
                .items_stretch()
                .flex_1()
                .min_h_0()
                .child(water)
                .child(rest.child(title).children(tuning).child(text).child(send))
                .into_any_element(),
            false => rest
                .child(title)
                .child(water)
                .children(tuning)
                .child(text)
                .child(send)
                .into_any_element(),
        }
    }
}
