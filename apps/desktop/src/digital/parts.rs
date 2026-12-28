// SPDX-License-Identifier: MPL-2.0

//! The parts of the Digital screen: what is sent, the contact, and the lists beside the text.

use gpui::{Context, Div, div, px, rgb};

use super::kit::*;
use super::tabs::WHOLE;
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

impl Side {
    pub const ALL: [(Side, &'static str); 4] = [
        (Side::Signals, "Signals"),
        (Side::History, "History"),
        (Side::Alarms, "Alarms"),
        (Side::Texts, "Texts"),
    ];
}

/// The pages of a phone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Text,
    Modes,
    Meters,
    Contact,
    Side(Side),
}

impl Page {
    pub const ALL: [(Page, &'static str); 8] = [
        (Page::Text, "Text"),
        (Page::Modes, "Modes"),
        (Page::Meters, "Meters"),
        (Page::Side(Side::Signals), "Signals"),
        (Page::Contact, "Contact"),
        (Page::Side(Side::History), "History"),
        (Page::Side(Side::Alarms), "Alarms"),
        (Page::Side(Side::Texts), "Texts"),
    ];
}

impl Station {
    pub fn show_digital_side(&mut self, side: Side) {
        self.digital.side = side;
        self.digital.page = Page::Side(side);
        if side == Side::Texts {
            self.list_digital_texts();
        }
    }

    pub fn show_digital_page(&mut self, page: Page) {
        match page {
            Page::Side(side) => self.show_digital_side(side),
            page => self.digital.page = page,
        }
    }

    /// Everybody in the band, the lowest frequency first.
    pub fn digital_signals(&self, cx: &mut Context<Self>) -> Div {
        let is_on = self.is_on(BAND);
        let has_band = !matches!(work(self.option(MODE), true), DigitalWork::Packets(_))
            && !DigitalMode::from_label(self.option(MODE)).is_some_and(|m| m.is_picture());
        let label = if is_on {
            "Stop reading the band"
        } else {
            "Read the whole band"
        };
        let switch =
            small_chip(BAND, label, is_on).on_click(Self::act(cx, Self::toggle_band_reading));
        let head = row()
            .flex_none()
            .gap(px(tight(6.0)))
            .children(has_band.then_some(switch))
            .children(self.info(BAND, cx));
        let rx = self.receivers.get(self.selected_on(Screen::Digital));
        let shift = rx.map_or(0.0, |r| r.frequency - r.received());
        let shown = rx.map_or(0.0, |r| self.shown_offset(r));
        let stations = self.reading_of(WHOLE).filter(|_| is_on);
        let rows: Vec<_> = stations
            .map_or(&[][..], |r| &r.stations)
            .iter()
            .map(|station| {
                let hz = station.hz + shift;
                let is_sure = station.quality >= SURE;
                let call = words::calls(&station.text).pop();
                let known = call.map(|c| {
                    let call = &station.text[c];
                    (call.to_uppercase(), self.known_call(call))
                });
                let is_loud = self.alarm_in(&station.text);
                let snr = station.snr.map(|s| format!("{s:.0} dB"));
                let first = row()
                    .gap(px(tight(8.0)))
                    .child(bold(mhz(hz + shown)).flex_none())
                    .children(known.map(|(call, known)| {
                        let color = known.color();
                        row()
                            .gap(px(tight(6.0)))
                            .child(bold(raw(call)))
                            .child(div().text_color(rgb(color)).child(known.label()))
                    }))
                    .child(div().flex_1())
                    .children(snr.map(|s| dim(s).flex_none()));
                entry(format!("signal {}", station.number), is_loud)
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .py(px(tight(4.0)))
                            .when(!is_sure, |d| d.text_color(rgb(hue().text_dim)))
                            .child(first)
                            .child(div().truncate().child(raw(tail(&station.text, 60)))),
                    )
                    .on_click(Self::act(cx, move |s| {
                        s.set_digital_place(s.digital.tabs.active, hz);
                        s.digital.page = Page::Text;
                    }))
            })
            .collect();
        let words = match (has_band, is_on, rows.is_empty()) {
            (false, ..) => Some("The whole band can be read in the text modes and in CW."),
            (_, false, _) => Some(
                "All stations of the mode in the 40 kHz around the receiver are read at once and listed here.",
            ),
            (_, _, true) => Some("Looking for signals"),
            _ => None,
        };
        let list = column()
            .id("signals of the band")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(words.map(dim))
            .children(rows);
        column()
            .flex_1()
            .min_h_0()
            .gap(px(tight(8.0)))
            .child(head)
            .child(self.scrolls("signals of the band", list, cx))
    }

    pub fn digital_side_content(&self, side: Side, cx: &mut Context<Self>) -> Div {
        match side {
            Side::Signals => self.digital_signals(cx),
            Side::History => self.digital_history(cx).flex_1().min_h_0(),
            Side::Alarms => self.digital_alarms(cx).flex_1().min_h_0(),
            Side::Texts => self.digital_texts(cx),
        }
    }

    /// What does not fit to the mode, and a button that puts it right.
    fn wrong_receiver(&self, cx: &mut Context<Self>) -> Option<Div> {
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
                .child(div().flex_1().child(words))
                .child(
                    small_chip("right receiver", format!("Use {wanted}"), true).on_click(
                        Self::act(cx, move |s| s.choose_digital(mode, s.is_on(REVERSED))),
                    ),
                ),
        )
    }

    /// The field for what is sent, and the macros.
    pub fn digital_send_part(&self, cx: &mut Context<Self>) -> Div {
        let chip = |id: &'static str, label: &'static str, on: bool| small_chip(id, label, on);
        card()
            .flex_none()
            .children(self.wrong_receiver(cx))
            .children(self.write_rows(&chip, cx))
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
