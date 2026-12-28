// SPDX-License-Identifier: MPL-2.0

//! The view "With others": the other stations, and when a satellite is in view of all of them at once.

use gpui::{Context, Div, relative, uniform_list};

use super::*;
use crate::orbit::SATELLITES;
use crate::reader::Rows;
use crate::sat::together::{Common, DAYS, EVERY, LIST, LOWEST, NAME, PLACE, WHICH, length, place};
use crate::words::raw;

/// Height of a line in the table.
const HIGH: f32 = 34.0;
/// Below this width the table has two lines for each time.
const NARROW: f32 = 620.0;
/// Width of a column with a station.
const STATION: f32 = 84.0;
const DAY: f32 = 100.0;
const TIME: f32 = 58.0;
const LONG: f32 = 76.0;

impl Station {
    pub(super) fn sat_together(&mut self, cx: &mut Context<Self>) -> Div {
        let width = self.sat_width();
        // Beside each other if there is room for both.
        let beside = width > 860.0;
        let stations = self.stations_card(cx);
        let table = self.together_card(if beside { width - 318.0 } else { width }, cx);
        match beside {
            true => column().child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(tight(8.0)))
                    .child(stations.w(px(310.0)).flex_none())
                    .child(table.flex_1().min_w_0().min_h_0()),
            ),
            false => column()
                .child(stations.flex_none().max_h(relative(0.45)))
                .child(table.flex_1().min_h_0()),
        }
    }

    fn stations_card(&self, cx: &mut Context<Self>) -> Div {
        let all = self.other_stations();
        let changing = self.sat.together.changing.filter(|i| *i < all.len());
        let lines = all.iter().enumerate().map(|(i, station)| {
            let words = match station.location() {
                Some(at) => {
                    let far = self.sky.home().map(|h| crate::logbook::between(at, h));
                    let far = far.map_or(String::new(), |km| format!(", {}", self.sat_far(km)));
                    format!("{}{far}", raw(&station.place))
                }
                None => "This is not a place".into(),
            };
            let name = raw(&station.name);
            line()
                .id(("station", i))
                .min_h(px(tight(44.0)))
                .cursor_pointer()
                .rounded(px(tight(7.0)))
                .when(changing == Some(i), |d| d.bg(rgb(hue().button)))
                .child(
                    checkbox(("ticked", i), station.on)
                        .named(name.clone())
                        .on_click(cx.listener(move |s, _: &gpui::ClickEvent, _, cx| {
                            cx.stop_propagation();
                            s.tick_station(i);
                            cx.notify();
                        })),
                )
                .child(two_lines(name, words))
                .child(dim("Change").flex_none().text_size(px(small())))
                .on_click(Self::act(cx, move |s| s.change_station(i)))
        });
        let lines: Vec<_> = lines.collect();
        let like = self.stations_like_typed().into_iter().map(|call| {
            let words = raw(&call);
            chip(SharedString::from(format!("like {call}")), words, false)
                .h(px(tight(30.0)))
                .on_click(Self::act(cx, move |s| {
                    s.texts.insert(NAME, call.clone());
                    s.add_typed_station();
                }))
        });
        let like: Vec<_> = like.collect();
        let typed = self.text(PLACE).trim();
        let wrong = !typed.is_empty() && self.editing != Some(PLACE) && place(typed).is_none();
        let buttons = row()
            .flex_wrap()
            .gap(px(tight(8.0)))
            .child(
                chip(
                    "add station",
                    if changing.is_some() { "Save" } else { "Add" },
                    MAIN,
                )
                .on_click(Self::act(cx, Self::add_typed_station)),
            )
            .children(changing.map(|i| {
                chip("remove station", "Remove", false)
                    .on_click(Self::act(cx, move |s| s.remove_station(i)))
            }))
            .children(changing.map(|_| {
                chip("leave station", "Cancel", false)
                    .on_click(Self::act(cx, Self::leave_station_form))
            }));
        let list = column()
            .id("stations")
            .flex_1()
            .min_h_0()
            .pr(px(tight(10.0)))
            .gap(px(tight(8.0)))
            .overflow_y_scroll()
            .children((!lines.is_empty()).then(|| column().flex_none().children(lines)))
            .child(self.named_field("Name or callsign", NAME, "Such as Q1ABC", cx))
            .children((!like.is_empty()).then(|| {
                row()
                    .flex_none()
                    .flex_wrap()
                    .gap(px(tight(6.0)))
                    .children(like)
            }))
            .child(self.named_field(
                "Locator or latitude, longitude",
                PLACE,
                "Empty: look it up",
                cx,
            ))
            .children(wrong.then(|| {
                dim("Such as JO40 or 50.45, 9.10")
                    .flex_none()
                    .text_size(px(small()))
            }))
            .child(buttons.flex_none());
        card()
            .min_h_0()
            .child(
                self.label("Other stations", LIST, cx)
                    .flex_none()
                    .font_weight(BOLD)
                    .text_color(rgb(hue().text_strong)),
            )
            .child(self.scrolls("stations", list, cx))
    }

    /// What is looked for, and the times.
    fn together_card(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let tracked = SATELLITES[self.tracked].name;
        let every = self.option(WHICH) == EVERY;
        let pick = |key: &'static str, value: String, cx: &mut Context<Self>| {
            let button = pill(key, format!("{value} {DOWN}"), false).relative();
            self.list_button(key, button, cx).flex_none()
        };
        let which = match every {
            true => crate::words::t(EVERY).to_string(),
            false => tracked.to_string(),
        };
        let ready = !self.together_now().is_empty();
        let head = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(8.0)))
            .child(pick(WHICH, which, cx))
            .children(self.info(WHICH, cx))
            .child(pick(DAYS, self.option(DAYS).into(), cx))
            .child(pick(LOWEST, format!("From {}", self.option(LOWEST)), cx))
            .children(self.info(LOWEST, cx))
            .child(div().flex_1())
            .when(ready, |d| {
                d.child(chip("copy", "Copy", false).on_click(Self::act(cx, Self::copy_together)))
                    .child(chip("save", "Save", false).on_click(Self::act(cx, Self::save_together)))
            });
        let found = self.together_now().to_vec();
        let box_ = card().gap(px(tight(8.0))).child(head);
        if found.is_empty() {
            let far = self.sky.home().is_none();
            return box_
                .child(dim(self.together_note()).whitespace_normal())
                .children(far.then(|| {
                    chip("My location", "My location", false)
                        .on_click(Self::act(cx, |s| s.open_settings("Station")))
                }));
        }
        let mut names = vec![self.own_name()];
        names.extend(self.stations_ticked().into_iter().map(|s| s.name));
        let inner = width - 2.0 * tight(14.0) - 16.0;
        let columns = Columns::new(inner, every, names.len());
        let title = (!columns.narrow).then(|| self.together_titles(&columns, &names));
        let count = match found.len() {
            1 => "One time, in ".to_string(),
            n => format!("{n} times, in "),
        };
        let count = match self.together_progress() {
            Some(_) => self.together_note(),
            None => format!("{count}{}", self.sat_zone()),
        };
        let list = Rows::of("common times", found.len());
        let handle = list.scroll();
        let rows = uniform_list(
            "common times",
            found.len(),
            cx.processor(
                move |this: &mut Self, range: std::ops::Range<usize>, _, cx| {
                    list.lines(&found, range, |i, common| {
                        this.common_line(i, common, &columns, &names, cx)
                    })
                },
            ),
        )
        .track_scroll(&handle);
        box_.child(dim(count).flex_none().text_size(px(small())))
            .children(title)
            .child(rows.flex_1().min_h_0())
    }

    /// In a line of the spots: puts the station into the list.
    pub(in crate::tablet) fn keep_station_button(
        &self,
        spot: &perfect_sdr_cluster::Spot,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let taken = spot.clone();
        row()
            .id(SharedString::from(format!(
                "keep {} {}",
                spot.call, spot.frequency
            )))
            .flex_none()
            .justify_center()
            .size(px(tight(28.0)))
            .rounded(px(tight(7.0)))
            .hover(|d| d.bg(rgb(hue().button_hover)))
            .child(icon("sat", 15.0, hue().text_dim))
            .named(format!("Add {} as a station for satellites", spot.call))
            .on_click(cx.listener(move |s, _: &gpui::ClickEvent, _, cx| {
                cx.stop_propagation();
                s.add_station_of_spot(&taken);
                cx.notify();
            }))
    }

    fn together_titles(&self, columns: &Columns, names: &[String]) -> Div {
        let text = |text: &'static str, wide: f32| div().flex_none().w(px(wide)).child(text);
        let line = row()
            .flex_none()
            .h(px(tight(26.0)))
            .whitespace_nowrap()
            .text_size(px(small()))
            .text_color(rgb(hue().text_dim))
            .children(
                columns
                    .every
                    .then(|| div().flex_1().min_w_0().child("Satellite")),
            )
            .child(text("Day", DAY))
            .child(text("From", TIME))
            .child(text("To", TIME))
            .child(text("Length", LONG))
            .child(text("Best", TIME));
        let names = names.iter().take(columns.stations);
        line.children(names.map(|n| {
            div()
                .flex_none()
                .w(px(STATION))
                .pr(px(6.0))
                .truncate()
                .child(raw(n))
        }))
    }

    fn common_line(
        &self,
        index: usize,
        common: &Common,
        columns: &Columns,
        names: &[String],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let day = format!(
            "{} {}",
            self.sat_weekday(common.from),
            &self.sat_date(common.from)[5..]
        );
        let (from, to) = (self.sat_minute(common.from), self.sat_minute(common.to));
        let name = SATELLITES[common.satellite].name;
        let long = length(common.to - common.from);
        let up = |v: &(f64, f64)| minus(format!("{:.0}°", v.1));
        let taken = common.clone();
        let line = row()
            .id(("common", index))
            .w_full()
            .whitespace_nowrap()
            .border_b_1()
            .border_color(rgb(hue().line))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(hue().button)))
            .on_click(Self::act(cx, move |s| s.show_common(&taken)));
        if columns.narrow {
            let views = names.iter().zip(&common.views);
            let views: Vec<_> = views
                .map(|(n, v)| format!("{} {}", raw(n), up(v)))
                .collect();
            let first = match columns.every {
                true => format!("{name}, {day}, {from} to {to}"),
                false => format!("{day}, {from} to {to}"),
            };
            return line
                .h(px(tight(50.0)))
                .child(two_lines(first, format!("{long}, {}", views.join(", "))));
        }
        let text = |text: String, wide: f32| div().flex_none().w(px(wide)).child(text);
        let far = columns.stations < common.views.len();
        line.h(px(tight(HIGH)))
            .children(columns.every.then(|| {
                bold(name)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(hue().text_strong))
            }))
            .child(text(day, DAY))
            .child(text(from, TIME).text_color(rgb(hue().text_strong)))
            .child(text(to, TIME).text_color(rgb(hue().text_strong)))
            .child(text(long, LONG))
            .child(text(self.sat_minute(common.best), TIME))
            .children(
                common.views[..columns.stations.min(common.views.len())]
                    .iter()
                    .map(|v| text(up(v), STATION)),
            )
            .when(far, |d| d.child(dim("\u{2026}")))
    }
}

/// What fits into a line of the table.
struct Columns {
    every: bool,
    narrow: bool,
    /// So many of the stations.
    stations: usize,
}

impl Columns {
    fn new(width: f32, every: bool, stations: usize) -> Self {
        let left = width - (DAY + 3.0 * TIME + LONG) - if every { 110.0 } else { 0.0 };
        let fit = (left / STATION).max(0.0) as usize;
        Self {
            every,
            narrow: width < NARROW - 80.0 || fit < 2,
            stations: stations.min(fit),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_fits() {
        assert!(Columns::new(380.0, true, 2).narrow);
        let wide = Columns::new(1400.0, true, 4);
        assert!(!wide.narrow && wide.stations == 4);
        assert_eq!(Columns::new(700.0, false, 9).stations, 4);
    }
}
