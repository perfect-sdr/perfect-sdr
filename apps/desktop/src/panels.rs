// SPDX-License-Identifier: MPL-2.0

//! What stands beside the spectrum: the memories and the transmit controls. Transmitting is an
//! example so far, and says so. The SSTV picture is in `sstv.rs`.

use gpui::{Context, Div, SharedString, Stateful, div, px, rgb};

use crate::borders::Part;
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;
use crate::words::prelude::*;

/// Rows of buttons of which one is chosen, and what is on them. The first is chosen at the start.
pub const CHOICES: [(&str, &[&str]); 1] = [("Picture mode", &crate::sstv::MODES)];

/// The usual folders of memories; the first shows them all. See `favorites.rs` for all the others.
pub const GROUPS: [&str; 5] = ["All", "Satellites", "Repeaters", "Broadcast", "Other"];

/// What can be chosen for one of them.
pub fn choices(name: &str) -> &'static [&'static str] {
    CHOICES.iter().find(|c| c.0 == name).map_or(&[], |c| c.1)
}

impl Station {
    /// The frame of a part at the right edge, with a line above it that says what it is.
    pub fn side(
        &self,
        id: &'static str,
        part: Part,
        note: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.scrolls(
            id,
            column()
                .id(id)
                .flex_none()
                .w(px(self.extent(part)))
                .bg(rgb(hue().panel))
                .overflow_y_scroll()
                .px(px(12.0))
                .py(px(10.0))
                .gap(px(9.0))
                .child(
                    row()
                        .flex_none()
                        .justify_between()
                        .gap(px(8.0))
                        .text_size(px(small()))
                        .line_height(px(15.0))
                        .text_color(rgb(hue().text_soft))
                        .child(div().min_w_0().child(note.into()))
                        .children(Module::at(part).and_then(|m| self.out_button(m, cx))),
                ),
            cx,
        )
    }

    pub fn choice(&self, name: &'static str) -> usize {
        self.choices.get(name).copied().unwrap_or(0)
    }

    pub fn set_choice(&mut self, name: &'static str, choice: usize) {
        self.choices.insert(name, choice);
        self.unsaved = true;
        self.sync();
    }

    /// Buttons of which one is chosen.
    pub fn choose(&self, name: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let labels = CHOICES
            .iter()
            .find(|c| c.0 == name)
            .map_or(&[][..], |c| c.1);
        let chosen = self.choice(name);
        let buttons: Vec<_> = labels
            .iter()
            .enumerate()
            .map(|(i, label)| {
                button(*label, *label, i == chosen)
                    .on_click(Self::act(cx, move |s| s.set_choice(name, i)))
            })
            .collect();
        row()
            .id(name)
            .flex_none()
            .flex_wrap()
            .gap(px(5.0))
            .children(buttons)
    }

    pub fn memory_list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        self.side("memories", Part::Memories, "Your saved frequencies", cx)
            .child(self.saved_list(cx))
    }
}
