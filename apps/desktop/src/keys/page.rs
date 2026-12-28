// SPDX-License-Identifier: MPL-2.0

//! The page Keyboard of the settings: the list of keys, finding a function for a new one, and the mouse wheel.

use gpui::{Context, Div, SharedString, Stateful, div, px, rgb};

use super::combination::{STAY, shown};
use super::{FIND, Named, Own, wheel};
use crate::dialogs::Item;
use crate::picked::{Picked, Saved};
use crate::records::FileWish;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

pub const PAGE: &str = "Keyboard";
pub const LIST: &str = "Your keys";
pub const ADD: &str = "Add a key";
pub const USUAL: &str = "The usual keys";
pub const SAVE: &str = "Save keys";
pub const LOAD: &str = "Load keys";

/// So many functions are shown for what was typed.
pub const HITS: usize = 8;

pub fn items() -> Vec<(&'static str, Item)> {
    use Item::*;
    let mut all = vec![
        (LIST, Part(Station::key_list)),
        (ADD, Part(Station::key_finder)),
        (
            USUAL,
            State(
                |s| match s.text(super::KEYS).is_empty() {
                    true => "In use".into(),
                    false => "You have your own".into(),
                },
                |s| {
                    let own = !s.text(super::KEYS).is_empty();
                    own.then_some(("Bring them back", Station::usual_keys))
                },
            ),
        ),
        (
            SAVE,
            State(
                |_| String::new(),
                |_| {
                    Some(("Save as", |s| {
                        s.file_wish = Some(FileWish::Write(Saved::Keys))
                    }))
                },
            ),
        ),
        (
            LOAD,
            State(
                |_| String::new(),
                |_| {
                    Some(("Import", |s| {
                        s.file_wish = Some(FileWish::Read(Picked::Keys))
                    }))
                },
            ),
        ),
        ("Mouse wheel and steps", Heading),
        (wheel::ROUND, Check),
        (wheel::BY_MODE, Check),
        (wheel::COARSE, Check),
    ];
    all.extend(wheel::STEPS.map(|s| (s.0, Options)));
    all.push(("Keys that stay as they are", Heading));
    all.extend(STAY.map(|(key, does)| (does, Info(key))));
    all.extend(crate::outgoing::KEYS.map(|(does, key)| (does, Info(key))));
    all
}

/// A function in the words of the app, with where it is.
pub fn named(does: &Named) -> Div {
    column()
        .flex_1()
        .min_w_0()
        .child(div().truncate().child(does.name.clone()))
        .children(
            (!does.group.is_empty())
                .then(|| dim(does.group.clone()).truncate().text_size(px(small()))),
        )
}

pub fn line(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    row()
        .id(id)
        .w_full()
        .min_h(px(tap(38.0)))
        .px(px(10.0))
        .py(px(4.0))
        .gap(px(10.0))
        .rounded(px(theme().radius))
        .bg(rgb(hue().button))
}

/// Asks to press something, or says why that was not possible.
pub fn asks(text: impl Into<SharedString>, buttons: Vec<Stateful<Div>>) -> Div {
    row()
        .w_full()
        .flex_wrap()
        .p(px(10.0))
        .gap(px(10.0))
        .rounded(px(theme().radius))
        .border_1()
        .border_color(rgb(hue().selected))
        .child(div().flex_1().min_w(px(160.0)).child(text.into()))
        .children(buttons)
}

impl Station {
    /// Every key, the ones for the same group together.
    fn key_list(&self, cx: &mut Context<Self>) -> Div {
        let all = self.own_keys();
        let lines = all.into_iter().map(|Own { key, does }| {
            let (id, gone, now) = (key.clone(), key.clone(), does.clone());
            let button = |what: &'static str| {
                button(SharedString::from(format!("{what} {id}")), what, false)
                    .named(format!("{what}, {}", shown(&id)))
                    .flex_none()
            };
            let (change, remove) = (button("Change"), button("Remove"));
            line(SharedString::from(format!("key {key}")))
                .child(
                    bold(shown(&key))
                        .flex_none()
                        .min_w(px(either(96.0, 130.0)))
                        .text_color(rgb(hue().text_strong)),
                )
                .child(named(&does))
                .child(change.on_click(Self::act(cx, move |s| {
                    s.record_key(now.clone(), Some(key.clone()))
                })))
                .child(remove.on_click(Self::act(cx, move |s| {
                    let done = s.remove_key(&gone);
                    s.or_say(done);
                })))
        });
        let lines: Vec<_> = lines.collect();
        let empty = lines.is_empty();
        column()
            .w_full()
            .gap(px(6.0))
            .children(
                self.key_question(cx)
                    .filter(|_| self.text(FIND).trim().is_empty()),
            )
            .children(lines)
            .when(empty, |d| d.child(dim("No key does anything")))
    }

    /// What the person is asked while a key is chosen.
    fn key_question(&self, cx: &mut Context<Self>) -> Option<Div> {
        if let Some((key, recording)) = &self.keys.conflict {
            let all = self.own_keys();
            let other = all.iter().find(|o| o.key == *key);
            let other = other.map(|o| o.does.name.clone()).unwrap_or_default();
            let take = button("take key", "Take it", MAIN).on_click(Self::act(cx, Self::take_key));
            let leave = button("leave key", "Cancel", false)
                .on_click(Self::act(cx, |s| s.keys.conflict = None));
            let text = format!(
                "{} already does this: {other}. Take it for this: {}?",
                shown(key),
                recording.does.name
            );
            return Some(asks(text, vec![leave, take]));
        }
        let recording = self.keys.recording.as_ref()?;
        let cancel =
            button("no key", "Cancel", false).on_click(Self::act(cx, |s| s.keys.recording = None));
        let asked = format!("Press the keys for this: {}", recording.does.name);
        let refused = self.keys.refused.clone();
        Some(asks(asked, vec![cancel]).children(refused.map(|r| div().w_full().child(r))))
    }

    /// A field for the name of a function, and what fits it.
    fn key_finder(&self, cx: &mut Context<Self>) -> Div {
        let hits = self.found_functions(self.text(FIND), HITS);
        let lines = hits.into_iter().enumerate().map(|(i, does)| {
            let has = self.key_of(&does.name);
            let wanted = does.clone();
            let name = format!("Choose key, {}", does.name);
            line(("found function", i))
                .child(named(&does))
                .children(has.map(|k| dim(k).flex_none()))
                .child(
                    button(("choose key", i), "Choose key", false)
                        .named(name)
                        .flex_none()
                        .on_click(Self::act(cx, move |s| s.record_key(wanted.clone(), None))),
                )
        });
        let lines: Vec<_> = lines.collect();
        column()
            .w_full()
            .gap(px(6.0))
            .child(self.field(FIND, "A function, such as push to talk or 1 kHz up", cx))
            // The list above may be out of sight.
            .children(
                self.key_question(cx)
                    .filter(|_| !self.text(FIND).trim().is_empty()),
            )
            .children(lines)
    }
}
