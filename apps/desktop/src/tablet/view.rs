// SPDX-License-Identifier: MPL-2.0

//! What stands below View on every screen with a waterfall: how it is drawn, from the colors to the scale.

use gpui::{AnyElement, Context, Div, SharedString, Stateful, div, px, rgb};

use super::*;
use crate::dialogs::Item;
use crate::digital::jobs::Job;
use crate::digital::map;
use crate::screen::khz;
use crate::waterfall;

impl Station {
    /// Opens [`Sheet::View`] on the screens beside Listen.
    pub(super) fn view_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.tablet.sheet == Some(Sheet::View);
        let button = match desk() {
            true => pill("view", format!("View {DOWN}"), on),
            false => round("view", "color", on),
        };
        self.sheet_button("view", Sheet::View, button, cx)
    }

    /// Everything about the waterfall that is not only for the Listen screen.
    pub(super) fn waterfall_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        // The lines of FT8 come from the slots, at their own pace.
        let speed = self.screen != Screen::Ft8;
        let mut rows = Vec::new();
        for (name, item) in waterfall::items(speed) {
            match item {
                Item::Options => rows.push(self.option_row(name, name, cx).into_any_element()),
                item => rows.extend(self.setting_rows(vec![(name, item)], cx)),
            }
        }
        let edit = line()
            .id("own colors")
            .cursor_pointer()
            .border_b_0()
            .child(div().flex_1().child("Make your own colors"))
            .child(dim(MORE))
            .on_click(Self::act(cx, |s| s.open_settings(waterfall::PAGE)));
        rows.push(edit.into_any_element());
        rows
    }

    /// The sheet of a screen that has one waterfall and no layouts.
    pub(super) fn view_other(&self, cx: &mut Context<Self>) -> Div {
        self.waterfall_view(true, cx)
    }

    fn waterfall_view(&self, with_head: bool, cx: &mut Context<Self>) -> Div {
        let mut switches = vec!["Peak hold", "Level scale"];
        if self.screen != Screen::Ft8 {
            switches.extend(["Signal names", "Band plan", "Persistence", "3D view"]);
        }
        let switches = switches
            .into_iter()
            .map(|name| self.switch_row(name, name, cx));
        let switches: Vec<_> = switches.collect();
        let [floor, contrast] = self.color_words();
        let zooms = self.screen != Screen::Ft8;
        let zoom = self.current().filter(|_| zooms);
        column()
            .when(with_head, |d| {
                d.child(self.sheet_head("Spectrum and waterfall", cx))
            })
            .children(zoom.map(|r| self.slide_row("Zoom", Slider::Zoom, khz(r.span), cx)))
            .child(self.slide_row("Floor", Slider::Floor, floor, cx))
            .child(self.slide_row("Contrast", Slider::Contrast, contrast, cx))
            .child(
                column()
                    .child(self.option_row("Signal", "Signal display", cx))
                    .child(self.option_row("Colors", "Colors", cx))
                    .children(switches)
                    .children(self.clock_rows(cx))
                    .children(self.waterfall_rows(cx)),
            )
    }

    /// The sheet of the Digital screen: which parts it shows, and the waterfall on a page of its own.
    pub(super) fn view_digital(&self, cx: &mut Context<Self>) -> Div {
        let on_water = self.tablet.digital_water;
        let tabs = Self::segments(
            "digital view",
            [(false, "Parts"), (true, "Waterfall")],
            Some(on_water),
            cx,
            |s, tab| s.tablet.digital_water = tab,
        );
        let body = match on_water {
            true => self.waterfall_view(false, cx),
            false => self.digital_parts(cx),
        };
        column()
            .child(self.sheet_head("View", cx))
            .child(tabs.bg(rgb(hue().panel)))
            .child(body)
    }

    /// The ready views, and a line with a tick for each part.
    fn digital_parts(&self, cx: &mut Context<Self>) -> Div {
        let quick = self.job() == Job::Quick;
        let views = map::View::ALL.into_iter();
        // The map and the list of all messages belong to the quick contacts.
        let views = views.filter(|v| quick || v.0 == map::View::Simple);
        let ready = Self::segments(
            "digital views",
            views,
            self.digital_view(),
            cx,
            |s, view| s.set_digital_view(view),
        );
        let part = |label: &'static str, on: bool| {
            line()
                .id(SharedString::from(format!("part {label}")))
                .named(label)
                .pressed(on)
                .min_h(px(sized(46.0, 32.0)))
                .py(px(0.0))
                .cursor_pointer()
                .child(
                    div()
                        .w(px(wide(18.0)))
                        .children(on.then(|| icon("check", wide(18.0), hue().text))),
                )
                .child(div().flex_1().child(label))
        };
        let parts = map::PARTS.into_iter().filter(|p| quick || p.0 != map::MAP);
        let lines: Vec<_> = parts
            .map(|(name, label)| {
                part(label, self.is_on(name))
                    .on_click(Self::act(cx, move |s| s.toggle_digital_part(name)))
            })
            .collect();
        let messages = quick.then(|| {
            part(map::MESSAGES, self.digital.all_messages)
                .border_b_0()
                .on_click(Self::act(cx, |s| {
                    s.digital.all_messages = !s.digital.all_messages;
                }))
        });
        let now = self.saved_view_now();
        let saved = self.saved_digital_views().into_iter().filter(|_| quick);
        let saved: Vec<_> = saved
            .map(|view| {
                let (name, gone) = (view.name.clone(), view.name.clone());
                let on = now.as_deref() == Some(name.as_str());
                let delete = div()
                    .id(SharedString::from(format!("delete view {name}")))
                    .named("Delete this view")
                    .cursor_pointer()
                    .child(icon("trash", wide(16.0), hue().text_soft))
                    .on_click(Self::act(cx, move |s| {
                        if let Err(why) = s.delete_saved_view(&gone) {
                            s.say(why);
                        }
                    }));
                line()
                    .id(SharedString::from(format!("saved view {name}")))
                    .named(raw(&name))
                    .pressed(on)
                    .min_h(px(sized(46.0, 32.0)))
                    .py(px(0.0))
                    .cursor_pointer()
                    .child(
                        div()
                            .w(px(wide(18.0)))
                            .children(on.then(|| icon("check", wide(18.0), hue().text))),
                    )
                    .child(div().flex_1().child(raw(&name)))
                    .on_click(Self::act(cx, move |s| {
                        if let Err(why) = s.use_saved_view(&name) {
                            s.say(why);
                        }
                    }))
                    .child(delete)
            })
            .collect();
        let save = quick.then(|| {
            line()
                .border_b_0()
                .gap(px(tight(6.0)))
                .child(
                    div()
                        .flex_1()
                        .child(self.field(map::NAME_OF_VIEW, "Name", cx)),
                )
                .child(
                    chip("save digital view", "Save this view", false)
                        .on_click(Self::act(cx, Self::press_save_view)),
                )
                .children(self.info(map::SAVED, cx))
        });
        column()
            .when(quick, |d| d.child(ready.bg(rgb(hue().panel))))
            .children(self.info("Digital view", cx))
            .children(lines)
            .children(messages)
            .children(saved)
            .children(save)
    }

    /// FT8 needs the right time.
    fn clock_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        match self.screen {
            Screen::Ft8 => self.setting_rows(crate::clock_check::comparing(), cx),
            _ => Vec::new(),
        }
    }

    /// The darkest level and the distance to the brightest one.
    fn color_words(&self) -> [String; 2] {
        let radio = self.current();
        let unit = match radio.is_some_and(Radio::is_sample) {
            true => "dBm",
            false => "dB",
        };
        let set = (self.value(Slider::Floor), self.value(Slider::Contrast));
        let ft8 = self.ft8.scope.borrow();
        let (floor, contrast) = match radio {
            _ if self.screen == Screen::Ft8 => ft8.colors(set.0, set.1),
            Some(radio) => radio.scope.borrow().colors(set.0, set.1),
            None => (0.0, 0.0),
        };
        let floor = format!("{floor:.0} {unit}").replace('-', "\u{2212}");
        [floor, format!("{contrast:.0} dB")]
    }
}
