// SPDX-License-Identifier: MPL-2.0

//! The online logbooks on a phone: all services, and one of them with its lists.

use gpui::{AnyElement, Context, SharedString, div, px, rgb};

use super::Page;
use super::kit::*;
use super::log::joined;
use crate::online_logs::PAGE;
use crate::online_logs::lists::{self, Do, LIST};
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

/// More would make the page slow, and nobody reads them on a phone.
const LINES: usize = 100;

impl Station {
    pub fn online_phone(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.large_title("Logbook", [], cx);
        let mut content = vec![self.log_parts_phone(cx).into_any_element()];
        for s in self.online_standings() {
            let service = s.service;
            content.push(
                entry(service.label())
                    .child(
                        two_lines(service.label(), s.words)
                            .when(s.trouble, |d| d.text_color(rgb(hue().transmit_text))),
                    )
                    .child(more(""))
                    .on_click(Self::act(cx, move |s| {
                        s.choose_online(service);
                        s.open_page(Page::OnlineLog);
                    }))
                    .into_any_element(),
            );
        }
        content.extend([
            caption("All services").into_any_element(),
            self.deed_line("Send to all", "", cx, Self::send_everywhere),
            self.deed_line("Fetch from all", "", cx, Self::fetch_everywhere),
        ]);
        self.rolls("online services", title, content, cx)
    }

    pub fn online_log_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let service = self.online_service();
        let account = chip("online account", "Account", false)
            .on_click(Self::act(cx, |s| s.open_settings(PAGE)));
        let title = self.small_title(service.label(), Some(account), cx);
        let mut content = Vec::new();
        for (words, wrong) in self.online_facts() {
            let words = remark(words).when(wrong, |d| d.text_color(rgb(hue().transmit_text)));
            content.push(words.into_any_element());
        }
        for (name, key) in self.online_switches() {
            content.push(self.switch_line(name, key, cx));
        }
        let list = self.online_list();
        let tabs = lists::of(service).map(|l| {
            let label = match self.online_count(l) {
                0 => l.to_string(),
                _ if l == lists::HISTORY || l == lists::TQSL_SAYS => l.to_string(),
                n => format!("{l} {n}"),
            };
            chip(l, label, l == list).on_click(Self::act(cx, move |s| s.set_option(LIST, l)))
        });
        let tabs: Vec<_> = tabs.collect();
        content.push(
            div()
                .flex_none()
                .pt(px(12.0))
                .child(strip("online lists", tabs))
                .into_any_element(),
        );
        for (name, run) in self.online_deeds(list) {
            content.push(self.deed_line(name, "", cx, run));
        }
        let lines = self.online_lines(list);
        if lines.is_empty() {
            content.push(remark(self.online_empty(list)).into_any_element());
        }
        let all = self.online_count(list);
        for (i, line) in lines.into_iter().take(LINES).enumerate() {
            let name = line.shown_name();
            let below = joined([line.about, line.note]);
            let deeds: Vec<_> = line
                .deeds
                .into_iter()
                .map(|deed| {
                    let label = deed.label();
                    chip((label, i), label, false).on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.do_online(deed.clone());
                        if matches!(deed, Do::Card(_)) && s.online_card().is_some() {
                            s.open_page(Page::OnlineCard);
                        }
                        cx.notify();
                    }))
                })
                .collect();
            let deeds = (!deeds.is_empty())
                .then(|| row().flex_wrap().gap(px(8.0)).pb(px(9.0)).children(deeds));
            content.push(
                entry(SharedString::from(format!("online line {i}")))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .child(two_lines(name, below))
                            .children(deeds),
                    )
                    .map(|d| match line.contact {
                        Some(id) => d.on_click(Self::act(cx, move |s| s.open_logged(&id))),
                        None => d.cursor_default(),
                    })
                    .into_any_element(),
            );
        }
        if all > LINES {
            content.push(remark(format!("The newest {LINES} of {all}")).into_any_element());
        }
        self.rolls("online log", title, content, cx)
    }

    pub fn online_card_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let shown = self.online_card();
        let shown = shown.map(|(call, c)| (call.to_string(), c.words.clone(), c.picture.clone()));
        let (call, words, picture) = shown.unwrap_or_default();
        let title = self.small_title(crate::words::raw(&call), None, cx);
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .children((!words.is_empty()).then(|| remark(words)))
            .children(picture.map(|p| {
                div()
                    .flex_1()
                    .min_h_0()
                    .p(px(SIDES))
                    .child(crate::sstv::fitted(p))
            }))
            .into_any_element()
    }
}
