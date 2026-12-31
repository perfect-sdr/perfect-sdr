// SPDX-License-Identifier: MPL-2.0

//! The parts of the Digital screen: what is sent, the contact, and the lists beside the text.

use gpui::{Context, Div, div, px};

use super::kit::*;
use super::*;
use crate::windows::Module;

/// The lists beside the text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Signals,
    History,
    Alarms,
    Texts,
}

/// The pages of a phone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    /// Who is on the air.
    #[default]
    List,
    /// The talk with one station.
    Talk,
    Modes,
    Tuning,
    Meters,
    Contact,
    /// What is behind the dots of the list and of the talk, and how it is sent.
    MoreList,
    MoreTalk,
    Sending,
}

impl Page {
    #[cfg(test)]
    pub const ALL: [Page; 9] = [
        Page::List,
        Page::Talk,
        Page::Modes,
        Page::Tuning,
        Page::Meters,
        Page::Contact,
        Page::MoreList,
        Page::MoreTalk,
        Page::Sending,
    ];

    /// The page that the way back leads to.
    pub fn before(self) -> Option<Self> {
        match self {
            Page::List => None,
            Page::Meters | Page::Contact | Page::MoreTalk | Page::Sending => Some(Page::Talk),
            _ => Some(Page::List),
        }
    }
}

impl Station {
    pub fn show_digital_side(&mut self, side: Side) {
        self.digital.side = side;
        self.digital.page = Page::List;
        if side == Side::Texts {
            self.list_digital_texts();
        }
    }

    pub fn digital_side_content(&self, side: Side, cx: &mut Context<Self>) -> Div {
        match side {
            // The list of the stations has a head of its own.
            Side::Signals => div(),
            Side::History => self.digital_history(cx).flex_1().min_h_0(),
            Side::Alarms => self.digital_alarms(cx).flex_1().min_h_0(),
            Side::Texts => self.digital_texts(cx),
        }
    }

    /// What does not fit to the mode, and a button that puts it right.
    pub fn wrong_receiver(&self, cx: &mut Context<Self>) -> Option<Div> {
        let rx = self.receivers.get(self.selected_on(Screen::Digital))?;
        let (fits, wanted) = match self.digital_work() {
            DigitalWork::Packets(PacketWay::Afsk1200 | PacketWay::Fsk9600) => {
                (rx.mode == Mode::Nfm, "NFM")
            }
            DigitalWork::Morse | DigitalWork::MorseBand => (rx.mode == Mode::Cw, "CW"),
            _ => (matches!(rx.mode, Mode::Usb | Mode::Lsb), "USB"),
        };
        if fits {
            return None;
        }
        let words = format!(
            "The receiver is in {}. This mode needs {wanted}.",
            rx.mode.label()
        );
        let mode = self.option(MODE);
        Some(
            row()
                .flex_none()
                .gap(px(tight(10.0)))
                .child(div().flex_shrink(1.0).min_w_0().child(words))
                .child(
                    small_chip("right receiver", format!("Use {wanted}"), true).on_click(
                        Self::act(cx, move |s| s.choose_digital(mode, s.is_on(REVERSED))),
                    ),
                ),
        )
    }

    /// The macros alone, for a window of their own.
    pub fn digital_macros_part(&self, cx: &mut Context<Self>) -> Div {
        let chip = |id: &'static str, label: &'static str, on: bool| small_chip(id, label, on);
        card()
            .flex_1()
            .min_h_0()
            .children(self.macro_row(&chip, cx))
    }

    pub fn digital_contact_part(&self, cx: &mut Context<Self>) -> Div {
        card()
            .flex_none()
            .children(
                self.out_button(Module::DigitalContact, cx)
                    .filter(|_| !phone())
                    .map(|b| row().justify_end().child(b)),
            )
            .child(self.digital_contact_pane(cx))
    }
}
