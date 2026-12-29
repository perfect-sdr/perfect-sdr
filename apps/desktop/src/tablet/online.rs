// SPDX-License-Identifier: MPL-2.0

//! The online logbooks: how it goes with each of them on the left, and what the chosen one has and lacks on the right.

use gpui::{AnyElement, Context, Div, Stateful, div, px, relative, rgb, uniform_list};

use super::*;
use crate::online_logs::PAGE;
use crate::online_logs::lists::{self, Do, LIST, Line, Standing};
use crate::reader::Rows;
use crate::words::prelude::*;

fn line_height() -> f32 {
    sized(54.0, 34.0)
}

fn trouble(wrong: bool) -> gpui::Rgba {
    rgb(match wrong {
        true => hue().transmit_text,
        false => hue().text_dim,
    })
}

impl Station {
    pub(super) fn online_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let upright = self.is_upright();
        let call = self.text("Callsign").trim().to_uppercase();
        let head = self
            .head(Some("Logbook"), cx)
            .children(self.log_parts(self.window.0 >= wide(1250.0), cx))
            .child(dim(crate::words::raw(&call)))
            .child(div().flex_1())
            .child(
                pictured("send everywhere", "out", "Send to all", false)
                    .on_click(Self::act(cx, Self::send_everywhere)),
            )
            .child(
                pictured("fetch everywhere", "in", "Fetch from all", false)
                    .on_click(Self::act(cx, Self::fetch_everywhere)),
            );
        let services = self.online_services(cx);
        let beside = match self.online_card().is_some() {
            true => self.online_card_card(cx),
            false => self.online_log_card(cx),
        };
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)));
        let body = match upright {
            true => body
                .flex_col()
                .child(services.flex_none().h(relative(0.34)))
                .child(beside.flex_1()),
            false => body
                .child(services.flex_none().w(px(wide(330.0))))
                .child(beside.flex_1().min_w_0()),
        };
        vec![head.into_any_element(), body.into_any_element()]
    }

    fn online_services(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.online_service();
        let one = |s: Standing| {
            let service = s.service;
            column()
                .id(service.label())
                .flex_none()
                .px(px(tight(10.0)))
                .py(px(tight(8.0)))
                .gap(px(tight(2.0)))
                .rounded(px(tight(10.0)))
                .cursor_pointer()
                .when(service == chosen, |d| d.bg(rgb(hue().button)))
                .child(match s.set_up {
                    true => bold(service.label()),
                    false => dim(service.label()),
                })
                .child(
                    div()
                        .text_size(px(small()))
                        .text_color(trouble(s.trouble))
                        .child(s.words),
                )
                .on_click(Self::act(cx, move |s| s.choose_online(service)))
        };
        let lines: Vec<_> = self.online_standings().into_iter().map(one).collect();
        let list = column()
            .id("online services")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(lines);
        card()
            .min_h_0()
            .p(px(tight(8.0)))
            .child(self.scrolls("online services", list, cx))
    }

    fn online_log_card(&self, cx: &mut Context<Self>) -> Div {
        let service = self.online_service();
        let title = row()
            .flex_none()
            .gap(px(tight(10.0)))
            .child(headline(service.label()).flex_none())
            .child(div().flex_1())
            .children((!service.website().is_empty()).then(|| {
                chip("online website", "Website", false).on_click(Self::act(cx, move |s| {
                    s.shared.open = Some(service.website().into());
                }))
            }))
            .child(self.set_up_button(PAGE, cx));
        if self.is_setting_up(PAGE) {
            // The service is chosen at the left.
            let items = crate::dialogs::items(PAGE, self.way(PAGE)).into_iter();
            let items = items.filter(|i| i.0 != crate::online_logs::WHICH);
            let rows: Vec<_> = match desk() {
                true => {
                    let _room = roomy();
                    let rows = items.map(|(name, item)| self.setting(name, item, cx));
                    vec![desk_settings::frame(rows.collect()).into_any_element()]
                }
                false => self.setting_rows(items.collect(), cx),
            };
            let page = column()
                .id("online account")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .gap(px(tight(4.0)))
                .children(rows)
                .child(dim(crate::online_logs::note(self.way(PAGE))).pt(px(tight(8.0))));
            return card()
                .min_h_0()
                .child(title)
                .child(self.scrolls("online account", page, cx));
        }
        let facts = self.online_facts().into_iter().map(|(words, wrong)| {
            div()
                .flex_none()
                .text_size(px(small()))
                .text_color(trouble(wrong))
                .child(words)
        });
        let facts: Vec<_> = facts.collect();
        let switches = self.online_switches().into_iter().map(|(name, key)| {
            row()
                .flex_none()
                .gap(px(tight(8.0)))
                .child(
                    checkbox(key, self.is_on(key)).on_click(Self::act(cx, move |s| s.toggle(key))),
                )
                .child(self.label(name, key, cx))
        });
        let switches: Vec<_> = switches.collect();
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
        let deeds = self.online_deeds(list).into_iter();
        let deeds = deeds.map(|(name, run)| {
            chip(
                gpui::SharedString::from(format!("deed {name}")),
                name,
                false,
            )
            .on_click(Self::act(cx, run))
        });
        let deeds: Vec<_> = deeds.collect();
        let wrap = || row().flex_none().flex_wrap().gap(px(tight(7.0)));
        card()
            .min_h_0()
            .child(title)
            .child(column().flex_none().gap(px(tight(3.0))).children(facts))
            .child(wrap().gap_x(px(tight(24.0))).children(switches))
            .child(wrap().children(tabs))
            .children((!deeds.is_empty()).then(|| wrap().children(deeds)))
            .child(self.online_table(list, cx))
    }

    fn online_table(&self, list: &'static str, cx: &mut Context<Self>) -> Div {
        let lines = self.online_lines(list);
        let (count, all) = (lines.len(), self.online_count(list));
        let empty = (count == 0).then(|| dim(self.online_empty(list)).p(px(tight(6.0))));
        let more = (all > count && count > 0).then(|| {
            dim(format!("The newest {count} of {all}"))
                .flex_none()
                .text_size(px(small()))
        });
        let rows = Rows::of("online lines", count);
        let handle = rows.scroll();
        let table = uniform_list(
            "online lines",
            count,
            cx.processor(move |_: &mut Self, range: std::ops::Range<usize>, _, cx| {
                rows.lines(&lines, range, |i, line| Self::online_line(i, line, cx))
            }),
        )
        .track_scroll(&handle);
        column()
            .flex_1()
            .min_h_0()
            .gap(px(tight(4.0)))
            .children(empty)
            .children(more)
            .child(table.flex_1().min_h_0())
    }

    fn online_line(index: usize, line: &Line, cx: &mut Context<Self>) -> AnyElement {
        let deeds: Vec<Stateful<Div>> = line
            .deeds
            .iter()
            .map(|deed| {
                let (label, deed): (_, Do) = (deed.label(), deed.clone());
                // The line below it opens the contact.
                chip(label, label, false).on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.do_online(deed.clone());
                    cx.notify();
                }))
            })
            .collect();
        // A sentence of the history needs the whole line.
        let is_contact = !line.deeds.is_empty() || line.contact.is_some();
        let name = match is_contact {
            true => bold(line.shown_name())
                .flex_none()
                .w(px(wide(110.0)))
                .truncate(),
            false => div().flex_1().min_w_0().truncate().child(line.shown_name()),
        };
        row()
            .id(("online line", index))
            .w_full()
            .h(px(line_height()))
            .pr(px(tight(10.0)))
            .gap(px(tight(10.0)))
            .border_b_1()
            .border_color(rgb(hue().line))
            .whitespace_nowrap()
            .child(name)
            .child(dim(line.about.clone()).flex_none())
            .children(
                is_contact.then(|| div().flex_1().min_w_0().truncate().child(line.note.clone())),
            )
            .children(deeds)
            .when_some(line.contact.clone(), |d, id| {
                d.cursor_pointer()
                    .on_click(Self::act(cx, move |s| s.show_award_contact(&id)))
            })
            .into_any_element()
    }

    /// A card that came through eQSL, where the list was.
    fn online_card_card(&self, cx: &mut Context<Self>) -> Div {
        let Some((call, shown)) = self.online_card() else {
            return card();
        };
        let title = row()
            .flex_none()
            .gap(px(tight(10.0)))
            .child(headline(format!("Card of {}", crate::words::raw(call))).flex_none())
            .child(div().flex_1())
            .child(
                chip("close eqsl card", "Close", false)
                    .on_click(Self::act(cx, Self::close_eqsl_card)),
            );
        card()
            .min_h_0()
            .child(title)
            .children((!shown.words.is_empty()).then(|| dim(shown.words.clone())))
            .children(
                shown
                    .picture
                    .clone()
                    .map(|p| div().flex_1().min_h_0().child(crate::sstv::fitted(p))),
            )
    }
}
