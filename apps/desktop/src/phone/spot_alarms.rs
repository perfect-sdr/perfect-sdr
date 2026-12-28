// SPDX-License-Identifier: MPL-2.0

//! Alarms for DX spots and the nodes of the cluster on a phone. What is on these pages is in `cluster/alarms.rs` and
//! `cluster/nodes.rs`.

use gpui::{AnyElement, Context, Div, Role, SharedString, Stateful, div, px, rgb};

use super::Page;
use super::kit::*;
use crate::cluster::parts::{Part, Press, Row};
use crate::station::*;
use crate::tablet::Sheet;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

impl Station {
    pub(super) fn alarms_line(&self, cx: &mut Context<Self>) -> AnyElement {
        self.page_line("Alarms", self.alarm_count(), Page::SpotAlarms, cx)
    }

    pub(super) fn nodes_line(&self, cx: &mut Context<Self>) -> AnyElement {
        self.page_line("Nodes", self.chosen_node_title(), Page::SpotNodes, cx)
    }

    pub(super) fn spot_alarms_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Alarms", None, cx);
        let content = self.part_lines(self.alarm_parts(), cx);
        self.rolls("spot alarms", title, content, cx)
    }

    pub(super) fn spot_alarm_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Alarm", None, cx);
        let content = self.part_lines(self.alarm_editor(), cx);
        self.rolls("spot alarm", title, content, cx)
    }

    pub(super) fn spot_nodes_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Nodes", None, cx);
        let content = self.part_lines(self.node_parts(), cx);
        self.rolls("spot nodes", title, content, cx)
    }

    pub(super) fn spot_node_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Node", None, cx);
        let content = self.part_lines(self.node_editor(), cx);
        self.rolls("spot node", title, content, cx)
    }

    /// Opens the list of alarms, in every layout.
    pub fn open_alarms(&mut self) {
        self.open_alarm_part(Sheet::Alarms, Page::SpotAlarms);
    }

    pub fn open_alarm_page(&mut self) {
        self.open_alarm_part(Sheet::Alarm, Page::SpotAlarm);
    }

    pub fn close_alarm_page(&mut self) {
        self.open_alarm_part(Sheet::Alarms, Page::SpotAlarms);
    }

    pub fn open_node_page(&mut self) {
        self.open_alarm_part(Sheet::Node, Page::SpotNode);
    }

    pub fn close_node_page(&mut self) {
        self.open_alarm_part(Sheet::Cluster, Page::SpotNodes);
    }

    fn open_alarm_part(&mut self, sheet: Sheet, page: Page) {
        let there = self.screen == Screen::Spots && self.opened().is_none();
        if !there {
            self.close_dialog();
            self.show(Screen::Spots);
        }
        match self.tablet.on {
            true => self.tablet.open(sheet),
            false => self.open_page(page),
        }
    }

    /// Draws what is on a page, see [`crate::cluster::parts`].
    fn part_lines(&self, parts: Vec<Part>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        parts.into_iter().map(|p| self.part_line(p, cx)).collect()
    }

    fn part_line(&self, part: Part, cx: &mut Context<Self>) -> AnyElement {
        match part {
            Part::Heading(name) => caption(name).into_any_element(),
            Part::Switch(name, key) => self.switch_line(name, key, cx),
            Part::Field(name, key, empty) => {
                self.typing_line(name, key, empty, cx).into_any_element()
            }
            Part::Choice(name, key) => self.option_line(name, key, cx),
            Part::Words(words, wrong) => remark(words)
                .when(wrong, |d| d.text_color(rgb(hue().transmit_text)))
                .into_any_element(),
            Part::Buttons(all) => Self::press_chips(all, cx).into_any_element(),
            Part::Grid(name, cells) => column()
                .flex_none()
                .pt(px(9.0))
                .border_b_1()
                .border_color(rgb(hue().line))
                .child(div().px(px(SIDES)).child(self.label(name, name, cx)))
                .child(Self::press_chips(cells, cx))
                .into_any_element(),
            Part::Row(row) => Self::part_entry(row, cx).into_any_element(),
            Part::Lines(lines) => column()
                .flex_none()
                .px(px(SIDES))
                .py(px(8.0))
                .overflow_hidden()
                .text_size(px(13.0))
                .text_color(rgb(hue().text_dim))
                .children(lines.into_iter().map(|l| div().child(raw(l))))
                .into_any_element(),
        }
    }

    fn press_chips(all: Vec<Press>, cx: &mut Context<Self>) -> Div {
        let chips: Vec<_> = all
            .into_iter()
            .map(|press| {
                let act = press.act;
                let text = if press.on {
                    hue().selected_text
                } else {
                    hue().text
                };
                chip(press.id, "", press.on)
                    .gap(px(7.0))
                    .children(press.picture.map(|p| icon(p, 18.0, text)))
                    .child(press.label)
                    .on_click(Self::act(cx, move |s| act(s)))
            })
            .collect();
        row()
            .flex_none()
            .flex_wrap()
            .gap(px(8.0))
            .px(px(SIDES))
            .py(px(7.0))
            .children(chips)
    }

    fn part_entry(row: Row, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = row.open;
        let switch = row.switch.map(|(name, on, act)| {
            toggle(on)
                .id(SharedString::from(format!("switch {}", row.id)))
                .cursor_pointer()
                .role(Role::Switch)
                .pressed(on)
                .named(name)
                .on_click(Self::act(cx, move |s| act(s)))
        });
        let mut buttons = row.buttons.into_iter();
        let change = buttons.find(|b| b.picture == Some("edit")).map(|press| {
            let act = press.act;
            chip_icon(press.id, "edit", false)
                .w(px(HIGH))
                .named(press.label)
                .on_click(Self::act(cx, move |s| act(s)))
        });
        entry(row.id)
            .child(two_lines(row.title, row.about))
            .children(row.chosen.then(|| icon("check", 20.0, hue().text_strong)))
            .children(change)
            .children(switch)
            .on_click(Self::act(cx, move |s| open(s)))
    }
}
