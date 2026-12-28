// SPDX-License-Identifier: MPL-2.0

//! Alarms for DX spots on a computer and an iPad: the block on the left card, the list and the page of one alarm.
//! What is on these pages is in `cluster/alarms.rs`.

use gpui::{AnyElement, Context, Div, Role, Stateful, div, px, rgb};

use super::*;
use crate::cluster::parts::{Part, Press, Row};
use crate::words::prelude::*;

impl Station {
    /// Below the quick alarms: the own ones, and silence for a while.
    pub(super) fn alarm_block(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let alarms = pictured(
            "spot alarms",
            "bell",
            format!("Alarms, {}", self.alarm_count()),
            false,
        );
        let alarms = self.sheet_button("spot alarms", Sheet::Alarms, alarms, cx);
        let mut parts = vec![row().child(alarms).into_any_element()];
        parts.extend(self.part_rows(self.silence_parts(), cx));
        parts
    }

    /// In the line above the spots. While alarms are silent it says so.
    pub(super) fn spot_alarm_words(&self) -> Div {
        match self.silence_words() {
            Some(words) => div().text_color(rgb(hue().transmit_text)).child(words),
            None => dim(format!("Alarms, {}", self.alarm_count())),
        }
    }

    pub(super) fn alarms_sheet(&self, cx: &mut Context<Self>) -> Div {
        column()
            .child(self.sheet_head("Alarms", cx))
            .children(self.part_rows(self.alarm_parts(), cx))
    }

    pub(super) fn spot_alarm_sheet(&self, cx: &mut Context<Self>) -> Div {
        column()
            .child(self.back_head("Change the alarm", Sheet::Alarms, cx))
            .children(self.part_rows(self.rule_editor(), cx))
    }

    /// The first line of a sheet that was opened from another one.
    pub(super) fn back_head(
        &self,
        title: &'static str,
        before: Sheet,
        cx: &mut Context<Self>,
    ) -> Div {
        let back = round("sheet back", "before", false)
            .on_click(Self::act(cx, move |s| s.tablet.sheet = Some(before)));
        row()
            .flex_none()
            .gap(px(tight(10.0)))
            .child(back)
            .child(self.sheet_head(title, cx).flex_1().min_w_0())
    }

    /// Draws what is on a page, see [`crate::cluster::parts`].
    pub(super) fn part_rows(&self, parts: Vec<Part>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        parts.into_iter().map(|p| self.part_row(p, cx)).collect()
    }

    fn part_row(&self, part: Part, cx: &mut Context<Self>) -> AnyElement {
        match part {
            Part::Heading(name) => self
                .label(name, name, cx)
                .flex_none()
                .pt(px(tight(8.0)))
                .font_weight(BOLD)
                .text_color(rgb(hue().text_strong))
                .into_any_element(),
            Part::Switch(name, key) => self.switch_row(name, key, cx).into_any_element(),
            Part::Field(name, key, empty) => {
                self.named_field(name, key, empty, cx).into_any_element()
            }
            Part::Choice(name, key) => self.option_row(name, key, cx).into_any_element(),
            Part::Words(words, wrong) => {
                Self::source_words((words.to_string(), wrong)).into_any_element()
            }
            Part::Buttons(all) => {
                let all: Vec<_> = all.into_iter().map(|p| Self::press_chip(p, cx)).collect();
                wrap(all).flex_none().into_any_element()
            }
            Part::Grid(name, cells) => {
                let cells: Vec<_> = cells.into_iter().map(|p| Self::press_chip(p, cx)).collect();
                line()
                    .child(self.label(name, name, cx).flex_none().w(px(wide(120.0))))
                    .child(wrap(cells).flex_1())
                    .into_any_element()
            }
            Part::Row(row) => Self::list_row(row, cx).into_any_element(),
            Part::Lines(lines) => column()
                .flex_none()
                .p(px(tight(10.0)))
                .rounded(px(tight(10.0)))
                .bg(rgb(hue().input))
                .overflow_hidden()
                .text_size(px(small()))
                .children(
                    lines
                        .into_iter()
                        .map(|l| div().whitespace_nowrap().child(raw(l))),
                )
                .into_any_element(),
        }
    }

    fn press_chip(press: Press, cx: &mut Context<Self>) -> Stateful<Div> {
        let act = press.act;
        let text = if press.on {
            hue().selected_text
        } else {
            hue().text
        };
        chip(press.id, "", press.on)
            .gap(px(tight(6.0)))
            .children(press.picture.map(|p| icon(p, wide(17.0), text)))
            .child(press.label)
            .on_click(Self::act(cx, move |s| act(s)))
    }

    fn list_row(row: Row, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = row.open;
        let switch = row.switch.map(|(name, on, act)| {
            let id = SharedString::from(format!("switch {}", row.id));
            checkbox(id, on)
                .role(Role::Switch)
                .named(name)
                .on_click(Self::act(cx, move |s| act(s)))
        });
        let buttons: Vec<_> = row
            .buttons
            .into_iter()
            .map(|press| {
                let act = press.act;
                round(press.id, press.picture.unwrap_or("edit"), false)
                    .w(px(wide(34.0)))
                    .h(px(tight(34.0)))
                    .named(press.label)
                    .on_click(Self::act(cx, move |s| act(s)))
            })
            .collect();
        line()
            .id(row.id)
            .cursor_pointer()
            .hover(|d| d.bg(rgb(hue().button)))
            .child(two_lines(row.title, row.about))
            .children(
                row.chosen
                    .then(|| icon("check", wide(18.0), hue().text_strong)),
            )
            .children(buttons)
            .children(switch)
            .on_click(Self::act(cx, move |s| open(s)))
    }
}
