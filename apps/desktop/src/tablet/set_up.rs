// SPDX-License-Identifier: MPL-2.0

//! How the page Set up of a screen looks on a computer and an iPad, see `crate::set_up`.

use gpui::{AnyElement, Context, Div, Stateful, div, px, rgb};

use super::*;
use crate::dialogs::Item;
use crate::set_up::{Content, Subject, TAB};
use crate::words::prelude::*;

/// Width of the settings beside the list of subjects.
const WIDE: f32 = 900.0;

/// The screens behind one entry of the menu, and what they are called beside its name.
pub const PICTURES: &[(Screen, &str)] = &[(Screen::Sstv, "SSTV"), (Screen::Weather, "Weather")];
pub const DIGITAL: &[(Screen, &str)] = &[
    (Screen::Digital, "Modes"),
    (Screen::Propagation, "Propagation"),
];
pub const AWARDS: &[(Screen, &str)] = &[
    (Screen::Awards, "My awards"),
    (Screen::Guide, "Contact guide"),
];

impl Station {
    /// The head of a screen that shares its entry of the menu with others: the name of the entry, and its screens.
    pub(super) fn shared_head(
        &self,
        title: &'static str,
        screens: &'static [(Screen, &'static str)],
        cx: &mut Context<Self>,
    ) -> Div {
        let here = screens.iter().map(|s| s.0).find(|s| *s == self.screen);
        let chosen = here.or(screens.first().map(|s| s.0));
        let tabs =
            Self::segments(
                title,
                screens.iter().copied(),
                chosen,
                cx,
                |s, screen| match screen {
                    Screen::Digital => s.show_last_digital(),
                    screen => s.show(screen),
                },
            );
        self.head(Some(title), cx).child(tabs.flex_none())
    }

    /// The head of a page that was opened from a screen: the way back, then its name.
    pub(super) fn page_head(
        &self,
        back: &'static str,
        to: Screen,
        title: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let leave =
            pill(("back", screen_number(title)), back, false).on_click(Self::act(cx, move |s| {
                match to {
                    Screen::Logbook => s.choose_log_part(crate::log_parts::Part::Contacts),
                    to => s.show(to),
                }
            }));
        let name = bold(title)
            .flex_none()
            .mr(px(tight(10.0)))
            .text_size(px(letters(26.0)))
            .line_height(px(wide(32.0)))
            .text_color(rgb(hue().text_strong));
        self.head(None, cx).child(leave.flex_none()).child(name)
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

    /// Settings as a page of a screen shows them: in frames on a computer, with the headings above them, and as one
    /// card on an iPad.
    pub(super) fn settings_in_frames(
        &self,
        items: Vec<(&'static str, Item)>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if !desk() {
            let rows = self.setting_rows(items, cx);
            return vec![card().flex_none().children(rows).into_any_element()];
        }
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
                Content::Items(items) => self.settings_in_frames(items, cx),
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
    screen.bytes().fold(0usize, |sum, b| {
        sum.wrapping_mul(31).wrapping_add(b as usize)
    })
}
