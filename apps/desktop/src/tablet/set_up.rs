// SPDX-License-Identifier: MPL-2.0

//! How the page Set up of a screen looks on a computer and an iPad, see `crate::set_up`.

use gpui::{AnyElement, Context, Div, SharedString, Stateful, div, px, rgb};

use super::*;
use crate::dialogs::Item;
use crate::set_up::{Content, Subject, TAB};
use crate::words::prelude::*;

/// One of the things a screen can show, for the row beside its name.
pub struct Choice<T> {
    pub value: T,
    pub label: SharedString,
    /// A few words below the name, shown where there is room.
    pub about: SharedString,
    pub mark: Mark,
}

pub enum Mark {
    Picture(&'static str),
    /// A lamp of this color, for something that is connected or not.
    #[allow(dead_code, reason = "for radios and antennas, which have a lamp")]
    Lamp(u32),
}

/// Width of the settings beside the list of subjects.
const WIDE: f32 = 900.0;

impl Station {
    /// What a screen can show, as large buttons beside its name: first choose what you want to do.
    pub(super) fn large_choices<T: Copy + PartialEq + 'static>(
        all: Vec<Choice<T>>,
        chosen: Option<T>,
        has_room: bool,
        cx: &mut Context<Self>,
        choose: impl Fn(&mut Self, T) + Copy + 'static,
    ) -> Vec<Stateful<Div>> {
        let one = |choice: Choice<T>| {
            let (value, on) = (choice.value, chosen == Some(choice.value));
            let color = match on {
                true => hue().selected_text,
                false => hue().text_dim,
            };
            let about = (has_room && !choice.about.is_empty()).then(|| {
                div()
                    .text_size(px(small()))
                    .line_height(px(wide(15.0)))
                    .font_weight(gpui::FontWeight::NORMAL)
                    .text_color(rgb(color))
                    .child(choice.about)
            });
            let mark = match choice.mark {
                Mark::Picture(picture) => icon(picture, wide(18.0), color).into_any_element(),
                Mark::Lamp(color) => div()
                    .flex_none()
                    .size(px(9.0))
                    .rounded_full()
                    .bg(rgb(color))
                    .into_any_element(),
            };
            chip(
                SharedString::from(format!("choice {}", choice.label)),
                "",
                on,
            )
            .h(px(tight(44.0)))
            .pl(px(tight(8.0)))
            .gap(px(tight(8.0)))
            .child(mark)
            .child(
                column()
                    .child(
                        div()
                            .line_height(px(wide(18.0)))
                            .child(choice.label.clone()),
                    )
                    .children(about),
            )
            .named(choice.label)
            .pressed(on)
            .on_click(Self::act(cx, move |s| choose(s, value)))
        };
        all.into_iter().map(one).collect()
    }

    /// The parts of the logbook, for the top of its screens.
    pub(super) fn log_parts(&self, has_room: bool, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        use crate::log_parts::Part;
        let all = Part::ALL.map(|part| Choice {
            value: part,
            label: part.label().into(),
            about: part.about().into(),
            mark: Mark::Picture(part.picture()),
        });
        Self::large_choices(
            all.into(),
            Some(self.logbook_part()),
            has_room,
            cx,
            Self::choose_log_part,
        )
    }

    /// The button at the upper right of a screen that opens its settings, and closes them again.
    pub(super) fn set_up_button(
        &self,
        screen: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let on = self.is_setting_up(screen);
        pictured(("set up", screen_number(screen)), "dsp", TAB, on)
            .pressed(on)
            .on_click(Self::act(cx, move |s| s.set_up(screen, !on)))
    }

    /// The tabs of a screen: what one does there at the left, Set up at the right.
    #[allow(dead_code, reason = "the screens take it over one after the other")]
    pub(super) fn screen_tabs<T: Copy + PartialEq + 'static>(
        &self,
        screen: &'static str,
        all: impl IntoIterator<Item = (T, &'static str)>,
        chosen: T,
        cx: &mut Context<Self>,
        choose: impl Fn(&mut Self, T) + Copy + 'static,
    ) -> Div {
        let chosen = (!self.is_setting_up(screen)).then_some(chosen);
        let tabs = Self::segments(screen, all, chosen, cx, move |s, value| {
            s.set_up(screen, false);
            choose(s, value)
        });
        row()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(div().min_w_0().child(tabs))
            .child(div().flex_1())
            .child(self.set_up_button(screen, cx))
    }

    /// The screen whose page Set up is open and has nothing but settings of the app, if there is one.
    pub(super) fn plain_set_up(&self, page: Option<Page>) -> Option<&'static str> {
        let name = match (page, self.screen) {
            (Some(Page::Recordings), _) => "Recordings",
            (Some(_), _) => return None,
            (None, Screen::Receive) => crate::set_up::LISTEN,
            (None, Screen::Ft8 | Screen::Digital) => "Digital",
            (None, Screen::Satellites) => "Satellites",
            (None, Screen::Propagation) => "Propagation",
            _ => return None,
        };
        self.is_setting_up(name).then_some(name)
    }

    /// Such a screen: its name, the way back, and the settings.
    pub(super) fn set_up_screen(
        &mut self,
        screen: &'static str,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let subjects = self.subjects_on(screen);
        let head = self
            .head(Some(screen), cx)
            .child(
                pill("back from set up", "\u{2039} Back", false)
                    .on_click(Self::act(cx, move |s| s.set_up(screen, false))),
            )
            .child(div().flex_1())
            .child(self.set_up_button(screen, cx));
        let body = column()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .child(self.set_up_page(screen, subjects, cx));
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// The links in Settings to the screens that have their settings themselves.
    pub(super) fn set_up_links(&self, cx: &mut Context<Self>) -> Div {
        let links = crate::set_up::SCREENS.iter().enumerate();
        let links = links.map(|(i, (screen, page))| {
            let page = *page;
            chip(("set up of", i), *screen, false)
                .named(format!("{TAB}, {screen}"))
                .on_click(Self::act(cx, move |s| s.open_settings(page)))
        });
        column()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(
                dim("Each screen has its own settings now, at its upper right under Set up:")
                    .whitespace_normal()
                    .text_size(px(small())),
            )
            .child(wrap(links))
    }

    /// The page itself: the subjects at the left, the settings of the open one beside them.
    pub(super) fn set_up_page(
        &mut self,
        screen: &'static str,
        mut subjects: Vec<Subject>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.subject_of(screen, &subjects);
        let narrow = self.is_upright() || self.window.0 < wide(1000.0);
        let lines: Vec<_> = subjects
            .iter()
            .enumerate()
            .map(|(i, subject)| {
                let name = subject.name;
                let words = subject.about.clone();
                let line = match narrow {
                    true => chip(("subject", i), name, i == open),
                    false => column()
                        .id(("subject", i))
                        .flex_none()
                        .px(px(tight(12.0)))
                        .py(px(tight(8.0)))
                        .gap(px(tight(2.0)))
                        .rounded(px(tight(10.0)))
                        .cursor_pointer()
                        .when(i == open, |d| d.bg(rgb(hue().button)))
                        .child(match i == open {
                            true => bold(name).text_color(rgb(hue().text_strong)),
                            false => div().child(name),
                        })
                        .children((!words.is_empty()).then(|| {
                            dim(crate::words::raw(&words))
                                .text_size(px(small()))
                                .truncate()
                        })),
                };
                line.pressed(i == open)
                    .on_click(Self::act(cx, move |s| s.set_up_at(screen, name)))
            })
            .collect();
        let content = match subjects.is_empty() {
            true => Vec::new(),
            false => match subjects.swap_remove(open).content {
                Content::Own(draw) => draw(self, cx),
                Content::Items(items) if desk() => {
                    let _room = roomy();
                    let (mut all, mut rows) = (Vec::new(), Vec::new());
                    for (name, item) in items {
                        if let Item::Heading = item {
                            if !rows.is_empty() {
                                let rows = std::mem::take(&mut rows);
                                all.push(desk_settings::frame(rows).into_any_element());
                            }
                            all.push(desk_settings::above_frame(name).into_any_element());
                            continue;
                        }
                        rows.push(self.setting(name, item, cx));
                    }
                    if !rows.is_empty() {
                        all.push(desk_settings::frame(rows).into_any_element());
                    }
                    all
                }
                Content::Items(items) => {
                    let rows = self.setting_rows(items, cx);
                    vec![card().flex_none().children(rows).into_any_element()]
                }
            },
        };
        let page = column()
            .id("set up page")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                column()
                    .w_full()
                    .max_w(px(WIDE))
                    .gap(px(tight(10.0)))
                    .pb(px(tight(12.0)))
                    .children(content),
            );
        let page = self.scrolls("set up page", page, cx);
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .gap(px(tight(10.0)))
            .text_size(px(normal()));
        match narrow {
            true => body
                .flex_col()
                .child(wrap(lines))
                .child(page)
                .into_any_element(),
            false => {
                let list = column()
                    .id("set up subjects")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(lines);
                let list = card()
                    .flex_none()
                    .w(px(wide(280.0)))
                    .min_h_0()
                    .p(px(tight(8.0)))
                    .child(self.scrolls("set up subjects", list, cx));
                body.child(list).child(page).into_any_element()
            }
        }
    }
}

/// A number for the name of a screen, so that the buttons of two screens are not called the same.
fn screen_number(screen: &str) -> usize {
    screen.bytes().fold(0, |sum, b| sum * 31 + b as usize)
}
