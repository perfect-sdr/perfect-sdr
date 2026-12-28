// SPDX-License-Identifier: MPL-2.0

//! What the tables of the satellites have in common: columns that fit the width, and the buttons to take a table along.

use gpui::{Context, Div, px, rgb};

use super::super::*;
use crate::sat::tables::{Column, TAKE, Way};
use crate::words::prelude::*;

/// Between two columns.
const GAP: f32 = 6.0;

/// The columns that have room, and how much wider than usual each of them is.
pub(super) struct Fit {
    pub columns: Vec<(usize, Column)>,
    pub stretch: f32,
}

impl Fit {
    pub fn into(columns: Vec<Column>, room: f32) -> Self {
        let mut columns: Vec<_> = columns.into_iter().enumerate().collect();
        let width = |all: &[(usize, Column)]| {
            let gaps = all.len().saturating_sub(1) as f32 * GAP;
            (all.iter().map(|c| wide(c.1.width)).sum::<f32>(), gaps)
        };
        loop {
            let (sum, gaps) = width(&columns);
            let last = columns.iter().map(|c| c.1.rank).max().unwrap_or(0);
            if sum + gaps <= room || last == 0 {
                let stretch = ((room - gaps) / sum.max(1.0)).clamp(0.8, 1.6);
                return Self { columns, stretch };
            }
            columns.retain(|c| c.1.rank < last);
        }
    }

    /// One line of the table with a cell for each column that is shown.
    pub fn line(&self, mut cell: impl FnMut(usize, &Column) -> AnyElement) -> Div {
        let cells = self.columns.iter().map(|(i, c)| {
            row()
                .flex_none()
                .w(px(wide(c.width) * self.stretch))
                .when(c.right, |d| d.justify_end())
                .child(cell(*i, c))
        });
        row()
            .w_full()
            .px(px(8.0))
            .gap(px(GAP))
            .whitespace_nowrap()
            .children(cells)
    }

    /// The names above the columns.
    pub fn head(&self) -> Div {
        self.line(|_, c| div().truncate().child(c.head()).into_any_element())
            .flex_none()
            .h(px(tight(28.0)))
            .border_b_1()
            .border_color(rgb(hue().line))
            .text_size(px(small()))
            .text_color(rgb(hue().text_dim))
    }
}

impl Station {
    /// The width that a view has beside the lists.
    pub(super) fn view_room(&self) -> f32 {
        let window = self.window.0;
        match (self.phone.on, desk()) {
            (true, _) => window - 20.0,
            (_, true) => window - RAIL - 320.0 - 30.0,
            _ if self.is_upright() => window - RAIL - 2.0 * tight(12.0),
            _ => window - RAIL - 350.0 - 3.0 * tight(12.0),
        }
    }

    /// How high a line of a table is: for a finger, or for a mouse.
    pub(super) fn pass_height() -> f32 {
        match fits_ipad() || phone() {
            true => tight(44.0),
            false => 30.0,
        }
    }

    /// Copy, save and print.
    pub(super) fn table_buttons(&self, cx: &mut Context<Self>) -> Div {
        let buttons = Way::BUTTONS.into_iter().map(|(way, name)| {
            chip(name, name, false)
                .h(px(tight(32.0)))
                .on_click(Self::act(cx, move |s| s.take_along(way)))
        });
        row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(6.0)))
            .children(buttons.collect::<Vec<_>>())
            .children(self.info(TAKE, cx))
    }

    /// An option as buttons that can be moved to the side if there is no room for all.
    pub(super) fn sliding_choice(
        &self,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        row()
            .id(SharedString::from(format!("choice {key}")))
            .min_w_0()
            .overflow_x_scroll()
            .child(self.option_segments(key, cx))
    }
}
