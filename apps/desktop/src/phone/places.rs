// SPDX-License-Identifier: MPL-2.0

//! What the five places of a phone begin with beside their screens: Digital asks what one wants to do, On air has three
//! screens side by side, and the other radios are behind the name of the radio.

use gpui::{AnyElement, Context, Div, IntoElement, Stateful, div, px, rgb};

use super::kit::*;
use super::{Page, Tab};
use crate::digital::jobs::Job;
use crate::digital::parts::Page as Part;
use crate::ft8::{PROTOCOL, PROTOCOLS};
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

/// The modes of typed text that the question offers. Every other one is one step further.
const TEXT_MODES: [&str; 3] = ["PSK31", "RTTY 45", "Olivia 8/500"];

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
    /// The title of a screen of On air, with the other two beside it.
    pub(super) fn air_title(
        &mut self,
        right: impl IntoIterator<Item = Stateful<Div>>,
        cx: &mut Context<Self>,
    ) -> Div {
        self.phone.air = Some(self.screen);
        let open = self.screen;
        let shown = Tab::OnAir.screens().iter().copied();
        let shown: Vec<_> = shown
            .filter(|s| *s == open || self.has_module(*s))
            .collect();
        let parts = shown.iter().map(|screen| {
            let screen = *screen;
            chip(("on air", screen as usize), screen.label(), screen == open)
                .pressed(screen == open)
                .on_click(Self::act(cx, move |s| s.show(screen)))
        });
        let parts: Vec<_> = parts.collect();
        let several = parts.len() > 1;
        column()
            .flex_none()
            .child(self.large_title("On air", right, cx))
            .when(several, |d| d.child(segments(parts)))
    }

    /// One thing to do in the question of Digital, with the buttons that begin it.
    fn ask_card(
        name: &'static str,
        about: &'static str,
        buttons: Vec<Stateful<Div>>,
    ) -> AnyElement {
        let buttons = buttons.into_iter().map(|b| b.flex_1().min_w(px(84.0)));
        card()
            .mb(px(10.0))
            .gap(px(2.0))
            .child(bold(name).text_size(px(17.0)))
            .child(dim(about).text_size(px(small())))
            .child(
                row()
                    .pt(px(10.0))
                    .gap(px(8.0))
                    .flex_wrap()
                    .children(buttons),
            )
            .into_any_element()
    }

    /// What is open in Digital now, in a few words.
    fn digital_now(&self) -> String {
        match self.screen {
            Screen::Ft8 => self.option(PROTOCOL).to_string(),
            Screen::Sstv => "SSTV".into(),
            Screen::Weather => "Weather".into(),
            _ => self.option(crate::digital::MODE).to_string(),
        }
    }

    /// Opens one of the things to do from the question, which is one step back from it.
    fn begin_digital(&mut self, begin: impl FnOnce(&mut Self)) {
        begin(self);
        self.phone.back = vec![Page::Ask];
    }

    /// Digital begins with a question, because what is done there has little in common.
    pub(super) fn ask_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let set_up = chip("set up digital", "Set up", false)
            .on_click(Self::act(cx, |s| s.open_settings(crate::digital::PAGE)));
        let title = self.large_title("Digital", [set_up], cx);
        let big = |id: &'static str, label: &'static str| large_button(id, label, false);
        let mut content = vec![
            dim("What do you want to do?")
                .px(px(SIDES))
                .pb(px(10.0))
                .text_size(px(17.0))
                .into_any_element(),
        ];
        if Tab::with(self.screen) == Tab::Digital && self.has_module(self.screen) {
            let open = large_button("go on", "Open", true).flex_none().px(px(18.0));
            content.push(
                card()
                    .flex_row()
                    .items_center()
                    .mb(px(14.0))
                    .border_1()
                    .border_color(rgb(hue().mark))
                    .child(two_lines(self.digital_now(), "Go on where you were"))
                    .child(open.on_click(Self::act(cx, |s| s.begin_digital(|_| {}))))
                    .into_any_element(),
            );
        }
        if self.has_module(Screen::Digital) {
            let quick = PROTOCOLS.iter().map(|p| {
                let p = *p;
                big(p, p).on_click(Self::act(cx, move |s| {
                    s.begin_digital(|s| {
                        s.choose_job(Job::Quick);
                        s.set_ft8_protocol(p);
                    })
                }))
            });
            let quick: Vec<_> = quick.collect();
            let about = "Short contacts that run by themselves";
            content.push(Self::ask_card(Job::Quick.label(), about, quick));
            let text = TEXT_MODES.map(|mode| {
                // The family is enough here, its variants are behind More.
                let family = mode.split(' ').next().unwrap_or(mode);
                big(mode, family).on_click(Self::act(cx, move |s| {
                    s.begin_digital(|s| {
                        s.choose_job(Job::Chat);
                        s.choose_digital(mode, false);
                    })
                }))
            });
            let mut text: Vec<_> = text.into();
            text.push(big("more modes", "More").on_click(Self::act(cx, |s| {
                s.begin_digital(|s| {
                    s.choose_job(Job::Chat);
                    s.digital.page = Part::Modes;
                })
            })));
            let about = "Write with the keyboard";
            content.push(Self::ask_card(Job::Chat.label(), about, text));
            let morse = big("morse", Job::Morse.label()).on_click(Self::act(cx, |s| {
                s.begin_digital(|s| s.choose_job(Job::Morse))
            }));
            let about = "Read and send CW";
            content.push(Self::ask_card(Job::Morse.label(), about, vec![morse]));
            let aprs = big("aprs", "APRS").on_click(Self::act(cx, |s| {
                s.begin_digital(|s| s.choose_job(Job::Places))
            }));
            let about = "Who is where";
            content.push(Self::ask_card(Job::Places.label(), about, vec![aprs]));
        }
        let pictures = [(Screen::Sstv, "SSTV"), (Screen::Weather, "Weather")];
        let pictures = pictures.into_iter().filter(|(s, _)| self.has_module(*s));
        let pictures = pictures.map(|(screen, name)| {
            big(name, name).on_click(Self::act(cx, move |s| s.begin_digital(|s| s.show(screen))))
        });
        let pictures: Vec<_> = pictures.collect();
        if !pictures.is_empty() {
            let about = "Receive and send pictures";
            content.push(Self::ask_card("Pictures", about, pictures));
        }
        self.rolls("ask digital", title, content, cx)
    }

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
