// SPDX-License-Identifier: MPL-2.0

//! The Stations screen of a computer and an iPad, see `stations.rs`.

use gpui::{Context, px};

use super::*;
use crate::public_view::Managed;
use crate::station_inside::Menu;
use crate::words::prelude::*;

impl Station {
    pub(super) fn stations_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.tablet.station_ways {
            return self.station_ways_page(cx);
        }
        if let Some(open) = self.open_screen(cx) {
            return self.managed_page(open, cx);
        }
        let known = self.known_stations();
        if self.tablet.station_new || known.is_empty() {
            return self.new_station_page(!known.is_empty(), cx);
        }
        let head = self
            .head(Some("My stations"), cx)
            .child(div().flex_1())
            .child(
                pictured("find stations", "hist", "Look again", false)
                    .on_click(Self::act(cx, Self::find_remote)),
            )
            .child(
                pictured("ways to stations", "map", "From outside your home", false)
                    .on_click(Self::act(cx, Self::show_remote)),
            )
            .child(
                pictured("add station", "plus", "Add a station", MAIN).on_click(Self::act(
                    cx,
                    |s| {
                        s.show_new_station("");
                        s.tablet.station_new = true;
                    },
                )),
            );
        let cards = known.into_iter().enumerate();
        let cards: Vec<_> = cards.map(|(i, k)| self.station_as_card(i, k, cx)).collect();
        let body = column()
            .id("station cards")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(tight(12.0)))
                    .children(cards),
            );
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// How a station is reached from outside the home, and this computer as a station: a page of My stations with
    /// the way back. The stations themselves are the cards of My stations, so their list is left out here.
    fn station_ways_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use crate::remote_page::STATIONS;
        let head = self
            .head(None, cx)
            .child(
                pill("back to stations", "\u{2039} My stations", false)
                    .flex_none()
                    .on_click(Self::act(cx, |s| s.tablet.station_ways = false)),
            )
            .child(
                bold(crate::remote::PAGE)
                    .flex_none()
                    .mx(px(tight(8.0)))
                    .text_size(px(letters(24.0)))
                    .text_color(rgb(hue().text_strong)),
            );
        let page = crate::remote::PAGE;
        let mut items = crate::dialogs::items(page, self.way(page));
        items.retain(|item| item.0 != "Your stations" && item.0 != STATIONS);
        let rows = self.setting_rows(items, cx);
        let body = card()
            .id("station ways")
            .flex_1()
            .min_h_0()
            .mx(px(tight(12.0)))
            .mb(px(tight(12.0)))
            .px(px(tight(26.0)))
            .py(px(tight(16.0)))
            .gap(px(tight(4.0)))
            .overflow_y_scroll()
            .children(rows);
        let body = self.scrolls("station ways", body, cx);
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// The guide for a new station as a page of its own, with the way back to all stations.
    fn new_station_page(&mut self, has_back: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let back = has_back.then(|| {
            pill("back to stations", "\u{2039} My stations", false)
                .flex_none()
                .on_click(Self::act(cx, |s| s.tablet.station_new = false))
        });
        let title = if has_back {
            "Add a station"
        } else {
            "My stations"
        };
        let head = self
            .head(None, cx)
            .children(back)
            .child(
                bold(title)
                    .flex_none()
                    .text_size(px(letters(26.0)))
                    .line_height(px(wide(32.0)))
                    .text_color(rgb(hue().text_strong)),
            )
            .child(div().flex_1())
            .child(
                pictured("ways to stations", "map", "From outside your home", false)
                    .on_click(Self::act(cx, Self::show_remote)),
            );
        let chosen = column()
            .id("station cards")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)))
            .children(self.station_cards(cx));
        let chosen = self.scrolls("station cards", chosen, cx);
        vec![head.into_any_element(), chosen.into_any_element()]
    }

    /// One station as a card with its picture: its name, its radios and how it is doing.
    fn station_as_card(
        &self,
        i: usize,
        known: crate::remote_page::Known,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (name, radios, color, state) = self.station_told(&known);
        let address = known.address;
        let is_saved = known.is_saved;
        card()
            .id(("station card", i))
            .named(format!("{}, {}", raw(&name), state))
            .flex_none()
            .w(px(wide(430.0)))
            .p(px(tight(20.0)))
            .gap(px(tight(6.0)))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(hue().header)))
            .child(
                row()
                    .justify_center()
                    .pb(px(tight(14.0)))
                    .child(station_picture(color)),
            )
            .child(
                bold(raw(&name))
                    .text_size(px(letters(19.0)))
                    .text_color(rgb(hue().text_strong))
                    .truncate(),
            )
            .children((!radios.is_empty()).then(|| dim(raw(radios)).truncate()))
            .child(
                row()
                    .gap(px(tight(8.0)))
                    .child(square(color, 10.0).rounded(px(5.0)))
                    .child(state),
            )
            .on_click(Self::act(cx, move |s| match is_saved {
                true => s.open_station(&address),
                false => {
                    s.show_new_station(&address);
                    s.tablet.station_new = true;
                }
            }))
            .into_any_element()
    }

    /// A station, or one page of it: the way back and the name, what can be done at the upper right, its tabs, then
    /// the chosen one.
    fn managed_page(&self, open: Managed, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Managed {
            back,
            title,
            state,
            deeds,
            menus,
            problems,
            parts,
            cards,
            bar,
        } = open;
        let menus = menus.into_iter().map(|menu| {
            let button = match menu {
                Menu::More => round("station more", "more", false).named("More"),
                menu => pictured(menu.key(), "edit", menu.title(), false),
            };
            self.sheet_button(menu.key(), Sheet::StationMenu(menu), button, cx)
        });
        let menus: Vec<_> = menus.collect();
        let head = self
            .head(None, cx)
            .child(
                pictured("leave station part", "before", back.clone(), false)
                    .named(back)
                    .on_click(Self::act(cx, Self::leave_station_part)),
            )
            .child(
                bold(title)
                    .flex_shrink(1.0)
                    .min_w_0()
                    .truncate()
                    .mx(px(tight(8.0)))
                    .text_size(px(letters(24.0)))
                    .text_color(rgb(hue().text_strong)),
            )
            .children(state.map(|(word, color)| {
                row()
                    .flex_none()
                    .gap(px(tight(7.0)))
                    .child(square(color, 10.0).rounded_full())
                    .child(dim(word))
            }))
            .child(div().flex_1())
            .children(deeds)
            .children(menus);
        let tabs = (!parts.is_empty()).then(|| {
            div()
                .id("station parts")
                .flex()
                .flex_wrap()
                .gap(px(tight(6.0)))
                .children(parts)
        });
        let top = column()
            .flex_none()
            .px(px(tight(12.0)))
            .pb(px(tight(10.0)))
            .gap(px(8.0))
            .children(tabs)
            .children(problems);
        let chosen = column()
            .id("station cards")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .gap(px(10.0))
            .children(cards);
        let chosen = self.scrolls("station cards", chosen, cx);
        let right = column()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(px(8.0))
            .child(chosen)
            .children(bar);
        let body = row()
            .flex_1()
            .min_h_0()
            .items_stretch()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)))
            .child(right);
        vec![
            head.into_any_element(),
            top.into_any_element(),
            body.into_any_element(),
        ]
    }

    /// A menu of the open station: each line opens a page with a way back.
    pub(super) fn station_menu_sheet(&self, menu: Menu, cx: &mut Context<Self>) -> Div {
        let lines = self.station_menu(menu).into_iter().map(|line| {
            let run = line.run;
            self.log_deed(line.picture, line.name, cx, move |s, _| {
                s.run_station_menu(run)
            })
        });
        column().children(lines)
    }
}

/// A station as a small drawing: a mast with its waves above the box that it stands on.
fn station_picture(color: u32) -> Div {
    let wave = |size: f32| {
        div()
            .absolute()
            .top(px(wide(26.0 - size / 2.0)))
            .left(px(wide(150.0 - size / 2.0)))
            .size(px(wide(size)))
            .rounded_full()
            .border_2()
            .border_color(rgb(hue().line))
    };
    div()
        .relative()
        .flex_none()
        .w(px(wide(300.0)))
        .h(px(wide(124.0)))
        .child(wave(84.0))
        .child(wave(52.0))
        .child(
            div()
                .absolute()
                .top(px(wide(19.0)))
                .left(px(wide(143.0)))
                .size(px(wide(14.0)))
                .rounded_full()
                .bg(rgb(color)),
        )
        .child(
            div()
                .absolute()
                .top(px(wide(30.0)))
                .left(px(wide(148.0)))
                .w(px(wide(4.0)))
                .h(px(wide(58.0)))
                .bg(rgb(hue().text_dim)),
        )
        .child(
            div()
                .absolute()
                .top(px(wide(86.0)))
                .left(px(wide(90.0)))
                .w(px(wide(120.0)))
                .h(px(wide(34.0)))
                .rounded(px(8.0))
                .bg(rgb(hue().button))
                .border_2()
                .border_color(rgb(hue().line)),
        )
}
