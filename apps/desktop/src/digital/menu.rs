// SPDX-License-Identifier: MPL-2.0

//! The lists of the Digital screen: what can be done at a place of the waterfall, and with a word of the text.

use gpui::{Context, Div, Stateful, div, px};

use super::families::families;
use super::kit::*;
use super::tabs::NAMES;
use super::water::{CENTER_MENU, PLACE_MENU, color_of};
use super::words::Field;
use super::*;
use crate::screen::mhz;

impl Station {
    /// The entries of such a list. `None` for the lists of the options.
    pub fn digital_menu(&self, name: &str, cx: &mut Context<Self>) -> Option<Vec<Stateful<Div>>> {
        match name {
            CENTER_MENU => Some(self.center_entries(cx)),
            PLACE_MENU => Some(self.place_entries(cx)),
            text::WORD_MENU => Some(self.word_entries(cx)),
            _ => None,
        }
    }

    fn place_entries(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let hz = self.digital.water.menu;
        if let Some(family) = self.digital.menu_family {
            return self.family_entries(family, hz, cx);
        }
        let rx = self.receivers.get(self.selected_on(Screen::Digital));
        let shown = rx.map_or(0.0, |rx| self.shown_offset(rx));
        let mut all = vec![
            entry("place", false)
                .cursor_default()
                .child(dim(format!("{} MHz", mhz(hz + shown)))),
        ];
        for (number, name) in NAMES.iter().enumerate() {
            let words = match number {
                0 => "Read and send here (Main)".to_string(),
                _ => format!("Read here too ({name})"),
            };
            let point = square(color_of(number), 9.0);
            all.push(
                entry(format!("here {name}"), false)
                    .child(point)
                    .child(words)
                    .on_click(Self::act(cx, move |s| s.set_digital_place(number, hz))),
            );
        }
        let is_band = matches!(
            self.digital_work(),
            DigitalWork::Band(_) | DigitalWork::MorseBand
        );
        if is_band {
            all.push(
                entry("answer here", false)
                    .child("Send to this station")
                    .on_click(Self::act(cx, move |s| s.answer_at(hz))),
            );
        }
        if rx.is_some_and(|rx| matches!(rx.mode, Mode::Usb | Mode::Lsb)) {
            all.push(
                entry("own tone here", false)
                    .child("Send here, read where it is now")
                    .on_click(Self::act(cx, move |s| s.lock_tone_at(hz))),
            );
        }
        all.push(
            entry("new tab here", false)
                .child("Open a new tab here")
                .on_click(Self::act(cx, move |s| {
                    s.add_digital_tab();
                    s.go_to_signal(hz);
                })),
        );
        all.push(
            entry("read again here", false)
                .child("Read the last minute here again")
                .on_click(Self::act(cx, move |s| {
                    s.set_digital_place(s.digital.tabs.active, hz);
                    s.read_digital_again();
                })),
        );
        let groups = families().into_iter().map(|family| {
            let position = self.popup.map(|p| p.position);
            entry(format!("here in {family}"), false)
                .child(div().flex_1().child(family))
                .child(dim("▸"))
                .on_click(Self::act(cx, move |s| {
                    s.digital.menu_family = Some(family);
                    // The list stays open with what belongs to the group.
                    s.popup = position.map(|position| Popup {
                        name: PLACE_MENU,
                        position,
                    });
                }))
        });
        all.extend(groups);
        all
    }

    fn family_entries(
        &self,
        family: &'static str,
        hz: f64,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let members = modes().into_iter().filter(|m| family_of(m) == family);
        let one = |mode: &'static str| {
            let on = self.option(MODE) == mode;
            entry(format!("read as {mode}"), on)
                .child(mode)
                .on_click(Self::act(cx, move |s| {
                    s.digital.menu_family = None;
                    s.choose_digital(mode, s.is_on(REVERSED));
                    s.go_to_signal(hz);
                }))
        };
        members.map(one).collect()
    }

    fn word_entries(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let word = self.digital.word.clone();
        let guess = words::guess(&word);
        let mut head = column().child(bold(raw(&word)));
        if guess == Some(Field::Call) {
            head = head.child(dim(self.known_words(&word)).text_size(px(small())));
        }
        let mut all = vec![entry("word", false).cursor_default().child(head)];
        // What it most likely is comes first.
        let others = Field::ALL.into_iter().filter(|f| Some(*f) != guess);
        for field in guess.into_iter().chain(others) {
            let word = word.clone();
            all.push(
                entry(format!("take as {}", field.label()), guess == Some(field))
                    .child(field.label())
                    .on_click(Self::act(cx, move |s| s.take_word(field, &word))),
            );
        }
        let copied = word.clone();
        all.push(
            entry("copy word", false)
                .child("Copy")
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.popup = None;
                    let item = gpui::ClipboardItem::new_string(copied.clone());
                    cx.write_to_clipboard(item);
                    cx.notify();
                })),
        );
        all
    }
}
