// SPDX-License-Identifier: MPL-2.0

//! Pages of a phone that lead to what belongs together: the other radios behind the name of the radio, the two kinds of
//! pictures, and the settings of the whole app behind the callsign.

use gpui::{AnyElement, Context, Div, IntoElement, Stateful, div, px};

use super::Page;
use super::kit::*;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

/// Pages of the settings that a phone shows where they are used, and no longer in the list behind the callsign.
pub const ELSEWHERE: [&str; 8] = [
    "Radios",
    crate::remote::PAGE,
    crate::bands::PAGE,
    "Transmit",
    crate::waterfall::PAGE,
    "Recording",
    crate::digital::PAGE,
    crate::cluster::ways::PAGE,
];

impl Station {
    /// SSTV and Weather are one place. Which of the two is open is chosen in one row, where the other parts of
    /// Digital have their modes.
    pub(super) fn picture_kinds(&self, cx: &mut Context<Self>) -> AnyElement {
        let kinds = [(Screen::Sstv, "SSTV"), (Screen::Weather, "Weather")];
        let kinds = kinds.into_iter().filter(|(s, _)| self.has_module(*s));
        let chips = kinds.map(|(screen, name)| {
            chip(name, name, self.screen == screen).on_click(Self::act(cx, move |s| {
                // The way back stays the one that led here.
                let back = std::mem::take(&mut s.phone.back);
                s.show(screen);
                s.phone.back = back;
            }))
        });
        strip("picture kinds", chips.collect::<Vec<_>>()).into_any_element()
    }

    /// Opens a screen from the page of the other radios, which is one step back from it.
    fn open_other_radio(&mut self, screen: Screen) {
        self.show(screen);
        self.phone.back = vec![Page::OtherRadios];
    }

    /// The radios that are no receivers here, and what is set for all radios.
    pub(super) fn other_radios_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Radios", None, cx);
        let mut content = Vec::new();
        for (screen, picture, name, about) in [
            (
                Screen::Rig,
                "radio",
                "Transceiver",
                "Your radio, on the screen",
            ),
            (
                Screen::Stations,
                "station",
                "My stations",
                "Your radio at home, from anywhere",
            ),
            (
                Screen::Handhelds,
                "handheld",
                "Handhelds",
                "What is in your handheld radios",
            ),
        ] {
            if !self.has_module(screen) {
                continue;
            }
            content.push(
                entry(name)
                    .child(icon(picture, 23.0, hue().text))
                    .child(two_lines(name, about))
                    .child(more(""))
                    .on_click(Self::act(cx, move |s| s.open_other_radio(screen)))
                    .into_any_element(),
            );
        }
        let radios = match self.radios.len() {
            0 => "None connected".to_string(),
            n => format!("{n} connected"),
        };
        content.extend([
            caption("Set up").into_any_element(),
            self.deed_line("Add or change a radio", radios, cx, |s| {
                s.dialog = Some(Dialog::Radios)
            }),
            self.deed_line("Correction and radio settings", "", cx, |s| {
                s.open_settings("Radios")
            }),
            self.deed_line(
                crate::remote::PAGE,
                self.setting_value(crate::remote::PAGE),
                cx,
                |s| s.open_settings(crate::remote::PAGE),
            ),
        ]);
        self.rolls("other radios", title, content, cx)
    }

    /// The callsign at the upper left of Listen: what is for the person and the whole app is behind it.
    pub(super) fn me_chip(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let call = self.text("Callsign").to_string();
        let blank = call.is_empty();
        chip("you and the app", "", false)
            .flex_none()
            .map(|d| match blank {
                true => d.w(px(HIGH)).child(icon("dsp", 20.0, hue().text)),
                false => d.child(div().font_weight(MEDIUM).child(crate::words::raw(call))),
            })
            .named("You and the app")
            .on_click(Self::act(cx, |s| {
                s.show(Screen::Receive);
                s.open_page(Page::Settings);
            }))
    }
}
