// SPDX-License-Identifier: MPL-2.0

//! The callbooks as a page of the logbook: those in use in their order and the others on the left, with the country
//! file, the test and the options below them, and what the chosen line has and needs on the right.

use gpui::{AnyElement, Context, Div, Stateful, div, px, relative, rgb};

use super::*;
use crate::dialogs::Item;
use crate::log_parts::{Beside, CALLBOOK};
use crate::lookup::Source;
use crate::words::prelude::*;
use crate::words::raw;

/// Width of the settings beside the list.
const WIDE: f32 = 900.0;

/// What is said while only the logbook and the country file answer.
const NONE: &str = "No callbook is in use. Only your logbook and the country file answer.";

fn trouble(wrong: bool) -> gpui::Rgba {
    rgb(match wrong {
        true => hue().transmit_text,
        false => hue().text_dim,
    })
}

/// The name above some lines of the list.
fn group(name: &'static str) -> AnyElement {
    dim(name)
        .flex_none()
        .text_size(px(small()))
        .px(px(tight(12.0)))
        .py(px(tight(8.0)))
        .into_any_element()
}

/// A line of the list, lit while what it stands for is beside the list.
fn entry(id: impl Into<gpui::ElementId>, active: bool) -> Stateful<Div> {
    row()
        .id(id)
        .pressed(active)
        .flex_none()
        .min_h(px(sized(52.0, 40.0)))
        .px(px(tight(12.0)))
        .py(px(tight(6.0)))
        .gap(px(tight(12.0)))
        .rounded(px(tight(10.0)))
        .cursor_pointer()
        .when(active, |d| d.bg(rgb(hue().button)))
        .when(!active, |d| d.hover(|d| d.bg(rgb(hue().header))))
}

/// The name of a line with a few words below it, if there are any.
fn named(name: &'static str, words: Option<Div>) -> Div {
    column()
        .flex_1()
        .min_w_0()
        .gap(px(2.0))
        .child(bold(name).truncate())
        .children(words.map(|w| w.text_size(px(small())).truncate()))
}

impl Station {
    /// The callbooks and the country file, in place of the contacts.
    pub(super) fn callbook_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let head = self.page_head("\u{2039} Logbook", Screen::Logbook, CALLBOOK, cx);
        let list = self.callbook_lines(cx);
        let beside = match self.callbook_beside() {
            Beside::Callbook => self.callbook_card(self.open_source(), cx),
            Beside::Test => self.callbook_test_card(cx),
            other => self.callbook_settings(other, cx),
        };
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)))
            .text_size(px(normal()));
        let body = match self.is_upright() {
            true => body
                .flex_col()
                .child(list.flex_none().h(relative(0.38)))
                .child(beside.flex_1()),
            false => body
                .child(list.flex_none().w(px(wide(330.0))))
                .child(beside.flex_1().min_w_0()),
        };
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// Everything that can answer: the callbooks in use with their place in the order, the others, and what belongs
    /// to all of them.
    fn callbook_lines(&self, cx: &mut Context<Self>) -> Div {
        let beside = self.callbook_beside();
        let open = (beside == Beside::Callbook).then(|| self.open_source());
        let listed = self.sources_listed();
        let mut lines = Vec::new();
        for on in [true, false] {
            let mut some = listed.iter().enumerate().filter(|s| s.1.1 == on).peekable();
            if some.peek().is_none() {
                continue;
            }
            lines.push(group(match on {
                true => "In use, in this order",
                false => "Not in use",
            }));
            for (i, (source, _)) in some {
                let source = *source;
                let active = open == Some(source);
                let wrong = on && self.callbook_lacks(source);
                let color = rgb(match (wrong, on) {
                    (true, _) => hue().transmit_text,
                    (_, true) => hue().text_strong,
                    _ => hue().text_dim,
                });
                // The place in the order, or a ring for one that is not asked.
                let mark = row()
                    .flex_none()
                    .justify_center()
                    .size(px(wide(22.0)))
                    .rounded_full()
                    .border_1()
                    .border_color(color)
                    .text_color(color)
                    .text_size(px(small()))
                    .children(on.then(|| raw((i + 1).to_string())));
                let words = on.then(|| {
                    div()
                        .text_color(trouble(wrong))
                        .child(self.callbook_state(source))
                });
                let line = entry(("callbook", i), active)
                    .child(mark)
                    .child(named(source.label(), words))
                    .children(active.then(|| icon("check", wide(17.0), hue().text_strong)))
                    .on_click(Self::act(cx, move |s| {
                        s.open_callbook(source);
                        s.scroll_up("callbook card");
                    }));
                lines.push(line.into_any_element());
            }
        }
        lines.push(rule().my(px(tight(6.0))).into_any_element());
        for (i, other) in Beside::OTHERS.into_iter().enumerate() {
            let active = beside == other;
            let words = match other {
                Beside::Countries => Some(self.country_file_words()),
                Beside::Test => self.lookup.test.as_ref().map(|t| t.0.clone()),
                _ => Some(self.completing_words()),
            };
            let words = words.filter(|w| !w.is_empty()).map(|w| match other {
                // A callsign is no word.
                Beside::Test => dim(raw(w)),
                _ => dim(w),
            });
            let picture = row()
                .flex_none()
                .justify_center()
                .size(px(wide(22.0)))
                .child(icon(other.picture(), wide(18.0), hue().text));
            let line = entry(("callbook part", i), active)
                .child(picture)
                .child(named(other.label(), words))
                .children(active.then(|| icon("check", wide(17.0), hue().text_strong)))
                .on_click(Self::act(cx, move |s| {
                    s.show_callbook_beside(other);
                    s.scroll_up("callbook settings");
                }));
            lines.push(line.into_any_element());
        }
        let list = column()
            .id("callbook lines")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(lines);
        card()
            .min_h_0()
            .p(px(tight(8.0)))
            .gap(px(4.0))
            .child(self.scrolls("callbook lines", list, cx))
    }

    /// One callbook: whether it is used and how it goes, its place in the order, and what it needs.
    fn callbook_card(&self, source: Source, cx: &mut Context<Self>) -> Div {
        let label = source.label();
        let order = self.sources();
        let place = order.iter().position(|s| *s == source);
        let on = place.is_some();
        let wrong = on && self.callbook_lacks(source);
        let switch = match on {
            true => chip("use callbook", "Do not use", false).named(format!("Do not use {label}")),
            false => pictured("use callbook", "plus", "Use", MAIN).named(format!("Use {label}")),
        };
        let title = row()
            .flex_none()
            .gap(px(tight(10.0)))
            .child(headline(label).flex_1().min_w_0().truncate())
            .child(switch.on_click(Self::act(cx, move |s| s.switch_source(source))));
        let state = match on {
            true => self.callbook_state(source),
            false => "Not in use".into(),
        };
        let comes = place.map(|at| match at.checked_sub(1).and_then(|b| order.get(b)) {
            Some(before) => format!("Comes after {}", before.label()),
            None => "Comes first".into(),
        });
        let steps = place.filter(|_| order.len() > 1).map(|at| {
            let up = (at > 0).then(|| {
                pictured("callbook up", "raise", "Move up", false)
                    .named(format!("Move up, {label}"))
                    .on_click(Self::act(cx, move |s| s.move_source(source, true)))
            });
            let down = (at + 1 < order.len()).then(|| {
                pictured("callbook down", "lower", "Move down", false)
                    .named(format!("Move down, {label}"))
                    .on_click(Self::act(cx, move |s| s.move_source(source, false)))
            });
            row()
                .flex_none()
                .gap(px(tight(7.0)))
                .children(up)
                .children(down)
        });
        let facts = column()
            .flex_1()
            .min_w(px(wide(220.0)))
            .gap(px(tight(5.0)))
            .child(
                div()
                    .text_color(match wrong {
                        true => rgb(hue().transmit_text),
                        false => rgb(hue().text_strong),
                    })
                    .child(state),
            )
            .children(comes.map(|c| dim(c).text_size(px(small()))))
            .children(
                (!self.has_callbook())
                    .then(|| dim(NONE).whitespace_normal().text_size(px(small()))),
            );
        let standing = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(12.0)))
            .p(px(tight(12.0)))
            .rounded(px(tight(10.0)))
            .bg(rgb(hue().header))
            .child(facts)
            .children(steps);
        let note = source.is_online().then(|| {
            dim(crate::lookup::NOTE)
                .whitespace_normal()
                .px(px(10.0))
                .text_size(px(small()))
        });
        let page = column()
            .id("callbook card")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                column()
                    .w_full()
                    .max_w(px(WIDE))
                    .gap(px(tight(12.0)))
                    .child(standing)
                    .child(self.callbook_details(source, cx))
                    .children(note),
            );
        card()
            .min_h_0()
            .child(title)
            .child(self.scrolls("callbook card", page, cx))
    }

    /// The place to see what every callbook in use answers.
    fn callbook_test_card(&self, cx: &mut Context<Self>) -> Div {
        let about = "Type any callsign to see what every callbook answers, word by word and without your keys and \
                     passwords. Without a callsign it takes your own.";
        let page = column()
            .id("callbook card")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                column()
                    .w_full()
                    .max_w(px(WIDE))
                    .gap(px(tight(12.0)))
                    .child(dim(about).whitespace_normal())
                    .children((!self.has_callbook()).then(|| dim(NONE).whitespace_normal()))
                    .child(self.callbook_test(cx)),
            );
        card()
            .min_h_0()
            .child(headline(Beside::Test.label()).flex_none())
            .child(self.scrolls("callbook card", page, cx))
    }

    /// The settings that are for all callbooks, or those of the country file and the awards.
    fn callbook_settings(&self, beside: Beside, cx: &mut Context<Self>) -> Div {
        let page = crate::lookup::PAGE;
        let countries = Beside::Countries.label();
        let mut items = Vec::new();
        // What stands before the first heading is the list and the test.
        let mut wanted = false;
        for (name, item) in crate::dialogs::items(page, self.way(page)) {
            let heading = matches!(item, Item::Heading);
            if heading {
                wanted = (name == countries) == (beside == Beside::Countries);
            }
            // The name of the countries is above the page already.
            if wanted && !(heading && name == countries) {
                items.push((name, item));
            }
        }
        // Completing the contacts needs somebody to ask and something to complete.
        let lacks = self.look_up_lacks().filter(|_| beside == Beside::Options);
        let page = column()
            .id("callbook settings")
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
                    .child(headline(beside.label()).flex_none().pl(px(4.0)))
                    .children(lacks.map(|why| dim(why).flex_none().pl(px(4.0))))
                    .children(self.settings_in_frames(items, cx)),
            );
        column()
            .min_h_0()
            .child(self.scrolls("callbook settings", page, cx))
    }
}
