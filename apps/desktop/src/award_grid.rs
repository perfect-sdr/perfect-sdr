// SPDX-License-Identifier: MPL-2.0

//! What the tables of awards look like on every device: the marks of the matrix, bars, and tables that are wider than
//! the screen.

use gpui::{Context, Div, ScrollHandle, Stateful, div, point, px, relative, rgb};
use perfect_sdr_entity::{Award, Row, Stage, Year};

use crate::award_lists::letter;
use crate::station::Station;
use crate::theme::*;
use crate::words::prelude::*;

pub const GREEN: u32 = 0x2f9e57;
pub const AMBER: u32 = 0xd99a1c;

/// The bar of an award that is complete.
pub fn done_bar() -> Div {
    div()
        .flex_none()
        .w_full()
        .h(px(4.0))
        .rounded(px(2.0))
        .bg(rgb(GREEN))
}

/// Which wide table is moved.
#[derive(Clone, Copy)]
pub enum Wide {
    Totals,
    Matrix,
}

/// What a stage means in the matrix, where everything confirmed has one letter.
pub fn stage_words(stage: Stage) -> &'static str {
    match stage {
        Stage::NotSubmitted => "Confirmed",
        Stage::Worked => "Not confirmed yet",
        Stage::Submitted => "Applied for",
        stage => stage.label(),
    }
}

/// A letter on its color, so that nobody has to tell the colors apart.
pub fn stage_mark(stage: Stage, width: f32, height: f32) -> Div {
    let (back, opacity, text) = match stage {
        Stage::Granted => (GREEN, 255, 0xffffff),
        Stage::Submitted => (hue().selected, 255, hue().selected_text),
        Stage::NotSubmitted => (GREEN, 85, hue().text_strong),
        Stage::Worked => (AMBER, 75, hue().text_strong),
    };
    row()
        .flex_none()
        .justify_center()
        .w(px(width))
        .h(px(height))
        .rounded(px(4.0))
        .bg(clear(back, opacity))
        .text_color(rgb(text))
        .text_size(px(small()))
        .child(crate::words::raw(letter(stage)))
}

/// The meaning of all marks.
pub fn legend() -> impl Iterator<Item = Div> {
    Stage::ALL.into_iter().rev().map(|stage| {
        row()
            .flex_none()
            .gap(px(5.0))
            .whitespace_nowrap()
            .text_size(px(small()))
            .child(stage_mark(stage, 20.0, 18.0))
            .child(stage_words(stage))
    })
}

/// How far something is, with what is confirmed.
pub fn thin_bar(part: f32) -> Div {
    div()
        .flex_none()
        .w_full()
        .h(px(4.0))
        .rounded(px(2.0))
        .bg(rgb(hue().button))
        .child(
            div()
                .h_full()
                .w(relative(part.clamp(0.0, 1.0)))
                .rounded(px(2.0))
                .bg(rgb(hue().selected)),
        )
}

impl Station {
    pub fn aside_of(&self, table: Wide) -> &ScrollHandle {
        &self.awards.look.aside[table as usize]
    }

    /// A table that moves sideways if it is wider than the screen. `width` is what it needs.
    pub fn sideways(
        &self,
        table: Wide,
        width: f32,
        content: impl IntoElement + 'static,
    ) -> Stateful<Div> {
        let name = match table {
            Wide::Totals => "award totals sideways",
            Wide::Matrix => "award matrix sideways",
        };
        let outer = div()
            .id(name)
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_x_scroll()
            .track_scroll(self.aside_of(table));
        // Up and down belongs to the list in it.
        gpui::StatefulInteractiveElement::restrict_scroll_to_axis(outer).child(
            column()
                .flex_grow(1.0)
                .flex_shrink_0()
                .min_w(px(width))
                .min_h_0()
                .child(content),
        )
    }

    /// Keeps the first column of such a table in sight. It has to be the last child of its line, to lie over the others.
    pub fn stays_left(&self, table: Wide, width: f32, back: u32) -> Div {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(-self.aside_of(table).offset().x)
            .w(px(width))
            .flex()
            .items_center()
            .bg(rgb(back))
    }

    /// Moves such a table by a part of what is in sight, for a mouse that has only one wheel.
    pub fn move_aside(&mut self, table: Wide, right: bool) {
        let handle = self.aside_of(table);
        let step = handle.bounds().size.width * 0.6;
        let to = handle.offset().x + if right { -step } else { step };
        let to = to.clamp(-handle.max_offset().x, px(0.0));
        handle.set_offset(point(to, handle.offset().y));
    }

    /// Whether a part of the table is hidden at the left and at the right.
    pub fn hidden_aside(&self, table: Wide) -> (bool, bool) {
        let handle = self.aside_of(table);
        let (at, most) = (-handle.offset().x, handle.max_offset().x);
        (at > px(1.0), at < most - px(1.0))
    }

    /// The way to the next class of a line of the totals: words, and from 0 to 1.
    pub fn class_of_row(&self, award: &Award, row: &Row) -> Option<(String, f32)> {
        let need = row.need?;
        let filter = &row.filter;
        // Such an award needs all bands, which one number cannot say.
        if award.each_band && filter.band.is_none() && filter.part.is_none() {
            let tally = self.tally(award, *filter);
            return Some((
                self.award_words(award, &tally),
                self.award_part(award, &tally),
            ));
        }
        let part = row.totals.confirmed as f32 / need.max(1) as f32;
        Some((format!("{} of {need}", row.totals.confirmed), part.min(1.0)))
    }

    /// The year that an award is about, if it begins again every year and nobody has chosen another one.
    pub fn year_of_award(&self, award: &Award) -> Option<String> {
        let base = self.award_filter();
        let chosen = base.from != 0 || base.to != 0;
        if award.year != Year::Each || chosen {
            return None;
        }
        let from = self.award_rows(award, base).first()?.filter.from;
        (from > 0).then(|| (from / 10_000).to_string())
    }

    /// Why a list is empty.
    pub fn nothing_here(&self) -> Div {
        dim(match self.contacts.is_empty() {
            true => "Nothing yet. Contacts in your logbook count by themselves.",
            false => "Nothing here.",
        })
    }

    /// Opens the contacts behind a mark of the matrix.
    pub fn open_award_cell(&mut self, column: &str, key: &str) {
        self.look_at_row(column);
        self.open_award_thing(key);
    }

    /// Opens the page with the rules of an award.
    pub fn open_rules(&mut self, link: &str) {
        self.shared.open = Some(link.to_string());
    }

    /// Prints from a button of any screen.
    pub fn print_award_now(
        cx: &mut Context<Self>,
    ) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
        cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
            this.print_award(cx);
            cx.notify();
        })
    }

    /// Chooses files with awards from a button of any screen.
    pub fn import_awards_now(
        cx: &mut Context<Self>,
    ) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
        cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
            this.choose_award_files(cx);
            cx.notify();
        })
    }

    /// Shows the folder with own awards from a button of any screen.
    pub fn show_award_folder(
        cx: &mut Context<Self>,
    ) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
        cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
            this.open_award_folder(cx);
            cx.notify();
        })
    }

    /// Prints labels for the contacts that are ticked.
    pub fn label_chosen_now(
        cx: &mut Context<Self>,
    ) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
        cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
            let ids = this.chosen_award_contacts();
            let result = this.labels_for(&ids, cx);
            this.tell(result);
            cx.notify();
        })
    }
}
