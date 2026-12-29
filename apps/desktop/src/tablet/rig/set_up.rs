// SPDX-License-Identifier: MPL-2.0

//! Set up of the Transceiver screen: everything that is done once for a radio, apart from operating it.
//!
//! The first subject leads through three steps, which radio it is, how it reaches this computer and where the cable is.
//! The other subjects are the settings that the page Transceiver of Settings had.

use gpui::Context;

use super::connections::lamp;
use super::*;
use crate::dialogs::Item;
use crate::set_up::Subject;
use crate::transceiver::garage::{NAME, ROLE};
use crate::transceiver::setup::{self, CABLE, LAN, MODEL, PRETEND};
use crate::transceiver::{
    FOLLOW, KEYER, PAGE, PROGRAMS, RADIO, SET_UP, SWITCH, WAY, beside, keyer,
};
use crate::words::prelude::*;
use crate::words::raw;

const TOGETHER: &str = "Together with other radios";

/// What the steps say themselves.
const IN_STEPS: [&str; 4] = ["Active radio", SWITCH, WAY, MODEL];

/// What the radio does beside the receivers of the app. The steps leave it to a subject of its own.
const BESIDE: [&str; 4] = [
    FOLLOW,
    beside::SPECTRUM,
    beside::SUB_SPECTRUM,
    beside::UPLINK,
];

/// A step with its number.
fn step(number: usize, title: &'static str) -> Div {
    let number = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(tight(24.0)))
        .rounded_full()
        .bg(rgb(hue().button))
        .text_size(px(small()))
        .child(raw(number.to_string()));
    row()
        .gap(px(tight(10.0)))
        .child(number)
        .child(headline(title).flex_1().min_w_0())
}

impl Station {
    /// The pages Connections and Programs are subjects of Set up here. Whoever still asks for them gets there.
    pub(super) fn settle_rig_page(&mut self) {
        let subject = match self.option(PAGE) {
            "Connections" => RADIO,
            "Programs" => PROGRAMS,
            _ => return,
        };
        self.set_up_at(SET_UP, subject);
        self.set_option(PAGE, "Radio");
    }

    pub(super) fn rig_subjects(&self) -> Vec<Subject> {
        let way = self.option(WAY);
        let has_model = [CABLE, LAN, PRETEND].contains(&way);
        let about = match has_model {
            true => self.option(MODEL),
            false => way,
        };
        let mut all = vec![Subject::own(RADIO, Self::radio_and_cable).about(about)];
        let items = setup::items(way).into_iter();
        let (beside, rest): (Vec<_>, Vec<_>) = items
            .filter(|(name, _)| !IN_STEPS.contains(name))
            .partition(|(name, _)| BESIDE.contains(name));
        let rest = rest
            .into_iter()
            .skip_while(|(_, item)| !matches!(item, Item::Heading));
        all.push(Subject::items("Waterfall and receiver", beside));
        for mut subject in crate::set_up::subjects("", rest.collect()) {
            subject.name = match subject.name {
                "Receiving" => "Sound",
                "Options" => "Details",
                name => name,
            };
            let is_sending = subject.name == "Transmitting";
            all.push(subject);
            if is_sending {
                let items = keyer::items(self.keyer_page());
                all.push(Subject::items(KEYER, items));
                all.push(Subject::own(PROGRAMS, Self::rig_programs));
                all.push(Subject::own(TOGETHER, |s, cx| {
                    vec![s.radios_together(cx).into_any_element()]
                }));
            }
        }
        // A station somewhere else is set up there; it has nothing to transmit with here.
        if !all.iter().any(|s| s.name == PROGRAMS) {
            all.push(Subject::own(PROGRAMS, Self::rig_programs));
        }
        let role = self.option(ROLE);
        for subject in &mut all {
            if subject.name == TOGETHER {
                subject.about = role.into();
            }
        }
        all
    }

    /// The ways to reach a radio, each with a line about what it is for.
    fn way_cards(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.option(WAY);
        let cards = Self::entries(WAY).into_iter().enumerate();
        wrap(cards.map(|(i, way)| {
            let on = way == chosen;
            let (back, color) = match on {
                true => (hue().selected, hue().selected_text),
                false => (hue().button, hue().text),
            };
            column()
                .id(("way to the radio", i))
                .named(way)
                .pressed(on)
                .flex_none()
                .w(px(wide(268.0)))
                .max_w_full()
                .min_h(px(tight(70.0)))
                .px(px(tight(12.0)))
                .py(px(tight(9.0)))
                .gap(px(tight(2.0)))
                .rounded(px(tight(10.0)))
                .cursor_pointer()
                .bg(rgb(back))
                .text_color(rgb(color))
                .child(bold(way))
                .child(
                    div()
                        .text_size(px(small()))
                        .whitespace_normal()
                        .when(!on, |d| d.text_color(rgb(hue().text_dim)))
                        .child(setup::in_short(way)),
                )
                .on_click(Self::act(cx, move |s| s.set_option(WAY, way)))
        }))
    }

    /// The three steps.
    fn radio_and_cable(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let way = self.option(WAY);
        let has_model = [CABLE, LAN, PRETEND].contains(&way);
        let which = card()
            .flex_none()
            .child(step(1, "Which radio is it?"))
            .children(has_model.then(|| self.choose_model(cx)))
            .child(
                self.named_field(NAME, NAME, "Like its model", cx)
                    .max_w(px(wide(460.0))),
            )
            .children(self.ask_to_remove(cx))
            .child(wrap([
                chip("copy radio", "Copy this radio", false).on_click(Self::act(cx, |s| {
                    let done = s.copy_transceiver();
                    s.or_say(done);
                })),
                chip("remove radio", "Remove this radio", false).on_click(Self::act(cx, |s| {
                    s.garage.removing = Some(s.garage.number());
                })),
            ]));
        let how = card()
            .flex_none()
            .child(step(2, "How does it reach this computer?"))
            .child(self.way_cards(cx))
            .child(dim(setup::note(way)).text_size(px(small())));
        let items = setup::items(way).into_iter();
        let items = items
            .take_while(|(_, item)| !matches!(item, Item::Heading))
            .filter(|(name, _)| !IN_STEPS.contains(name) && !BESIDE.contains(name));
        let on = self.is_on(SWITCH);
        let light = self.radios_shown().into_iter().find(|r| r.is_active);
        let state = row()
            .gap(px(tight(10.0)))
            .children(light.map(|r| lamp(r.light)))
            .child(div().flex_1().min_w_0().child(self.transceiver_words()))
            .child(
                chip(
                    "connect in set up",
                    if on { "Disconnect" } else { "Connect" },
                    !on,
                )
                .on_click(Self::act(cx, Self::press_connect)),
            );
        let title = match way {
            CABLE => "Where is the cable?",
            _ => "Where is it?",
        };
        let place = card()
            .flex_none()
            .child(step(3, title))
            .children(self.rig_settings(items.collect(), cx))
            .children((way == CABLE).then(|| self.finding(cx)))
            .child(state);
        let mut all = vec![
            which.into_any_element(),
            how.into_any_element(),
            place.into_any_element(),
        ];
        all.extend(
            self.setting_up(cx)
                .map(|c| c.flex_none().into_any_element()),
        );
        all
    }
}
